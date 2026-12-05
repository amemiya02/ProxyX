//! Root CA management and on-the-fly leaf certificates.
//!
//! Every leaf shares one ECDSA P-256 key, so minting a certificate for a new
//! host is a single signature (tens of microseconds). The finished
//! `ServerConfig` is cached per host.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use dashmap::DashMap;
use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose, PKCS_ECDSA_P256_SHA256, SanType, SerialNumber,
};
use rustls::ServerConfig;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use time::{Duration, OffsetDateTime};

use crate::Error;

const CA_CERT_FILE: &str = "proxyx-ca.pem";
const CA_KEY_FILE: &str = "proxyx-ca.key";
const CA_COMMON_NAME: &str = "ProxyX Root CA";

pub struct CertAuthority {
    cert_path: PathBuf,
    cert_pem: String,
    cert_der: CertificateDer<'static>,
    issuer: Issuer<'static, KeyPair>,
    leaf_key: KeyPair,
    leaf_key_der: Vec<u8>,
    provider: Arc<rustls::crypto::CryptoProvider>,
    ticketer: Option<Arc<dyn rustls::server::ProducesTickets>>,
    cache: DashMap<String, Arc<ServerConfig>>,
    serial: AtomicU64,
}

fn ca_params() -> CertificateParams {
    let mut params = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, CA_COMMON_NAME);
    dn.push(DnType::OrganizationName, "ProxyX");
    params.distinguished_name = dn;
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    params
}

impl CertAuthority {
    /// Load the CA from `dir`, creating a new one on first run.
    pub fn load_or_create(dir: &Path) -> Result<Self, Error> {
        std::fs::create_dir_all(dir)?;
        let cert_path = dir.join(CA_CERT_FILE);
        let key_path = dir.join(CA_KEY_FILE);

        let (cert_pem, key) = if cert_path.exists() && key_path.exists() {
            let key = KeyPair::from_pem(&std::fs::read_to_string(&key_path)?)
                .map_err(|e| Error::Cert(e.to_string()))?;
            (std::fs::read_to_string(&cert_path)?, key)
        } else {
            let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)
                .map_err(|e| Error::Cert(e.to_string()))?;
            let mut params = ca_params();
            let now = OffsetDateTime::now_utc();
            params.not_before = now - Duration::days(1);
            params.not_after = now + Duration::days(3650);
            let cert = params
                .self_signed(&key)
                .map_err(|e| Error::Cert(e.to_string()))?;
            let pem = cert.pem();
            write_private(&key_path, key.serialize_pem().as_bytes())?;
            std::fs::write(&cert_path, &pem)?;
            (pem, key)
        };

        let cert_der = CertificateDer::from_pem_slice(cert_pem.as_bytes())
            .map_err(|e| Error::Cert(e.to_string()))?;
        // The issuer only needs the subject name, key-id method and key; these
        // are fixed, so the stored certificate never has to be parsed back.
        let issuer = Issuer::new(ca_params(), key);

        let leaf_key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)
            .map_err(|e| Error::Cert(e.to_string()))?;
        let leaf_key_der = leaf_key.serialize_der();
        let ticketer = rustls::crypto::ring::Ticketer::new().ok();

        Ok(Self {
            cert_path,
            cert_pem,
            cert_der,
            issuer,
            leaf_key,
            leaf_key_der,
            provider: crate::util::crypto_provider(),
            ticketer,
            cache: DashMap::new(),
            serial: AtomicU64::new(1),
        })
    }

    pub fn cert_pem(&self) -> &str {
        &self.cert_pem
    }

    pub fn cert_der(&self) -> &[u8] {
        &self.cert_der
    }

    pub fn cert_path(&self) -> &Path {
        &self.cert_path
    }

    /// TLS server configuration presenting a certificate for `host`.
    pub fn server_config(&self, host: &str) -> Result<Arc<ServerConfig>, Error> {
        if let Some(cfg) = self.cache.get(host) {
            return Ok(cfg.clone());
        }
        let cfg = Arc::new(self.build(host)?);
        // Bound the cache; hosts are re-minted cheaply if they come back.
        if self.cache.len() > 4096 {
            self.cache.clear();
        }
        self.cache.insert(host.to_owned(), cfg.clone());
        Ok(cfg)
    }

    fn build(&self, host: &str) -> Result<ServerConfig, Error> {
        let mut params = CertificateParams::default();
        params.subject_alt_names = vec![match host.parse::<std::net::IpAddr>() {
            Ok(ip) => SanType::IpAddress(ip),
            Err(_) => SanType::DnsName(
                host.to_owned()
                    .try_into()
                    .map_err(|_| Error::Cert(format!("invalid host name: {host}")))?,
            ),
        }];
        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, host);
        params.distinguished_name = dn;
        params.is_ca = IsCa::NoCa;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.use_authority_key_identifier_extension = true;
        let now = OffsetDateTime::now_utc();
        params.not_before = now - Duration::days(2);
        params.not_after = now + Duration::days(365);
        // Unique serials: browsers reject two certificates from one issuer
        // that share a serial number.
        let mut serial = [0u8; 16];
        serial[..8].copy_from_slice(&(now.unix_timestamp_nanos() as u64).to_be_bytes());
        serial[8..].copy_from_slice(&self.serial.fetch_add(1, Ordering::Relaxed).to_be_bytes());
        serial[0] &= 0x7f;
        params.serial_number = Some(SerialNumber::from_slice(&serial));

        let leaf = params
            .signed_by(&self.leaf_key, &self.issuer)
            .map_err(|e| Error::Cert(e.to_string()))?;

        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.leaf_key_der.clone()));
        let mut cfg = ServerConfig::builder_with_provider(self.provider.clone())
            .with_safe_default_protocol_versions()
            .map_err(|e| Error::Cert(e.to_string()))?
            .with_no_client_auth()
            .with_single_cert(vec![leaf.der().clone(), self.cert_der.clone()], key)
            .map_err(|e| Error::Cert(e.to_string()))?;
        cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        if let Some(t) = &self.ticketer {
            cfg.ticketer = t.clone();
        }
        Ok(cfg)
    }
}

fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        f.write_all(data)
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, data)
    }
}
