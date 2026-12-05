<div align="center">

<img src="assets/icon.png" width="128" height="128" alt="ProxyX 图标">

# ProxyX

**快速、开源的 HTTP/HTTPS 抓包与调试代理，支持 macOS、Windows 和 Linux。**

查看应用发出的每一个请求，解密 HTTPS，模拟和改写流量——
一个用 Rust 和 Tauri 构建、手感接近原生的桌面应用。

[![Release](https://img.shields.io/github/v/release/amemiya02/ProxyX?color=6474ff&label=release)](https://github.com/amemiya02/ProxyX/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/amemiya02/ProxyX/ci.yml?branch=main&label=CI)](https://github.com/amemiya02/ProxyX/actions/workflows/ci.yml)
[![Downloads](https://img.shields.io/github/downloads/amemiya02/ProxyX/total?color=2fb878)](https://github.com/amemiya02/ProxyX/releases)
[![License: MIT](https://img.shields.io/github/license/amemiya02/ProxyX?color=blue)](LICENSE)
![Platforms](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-8b99ff)
![Rust](https://img.shields.io/badge/Rust-2024-dea584?logo=rust&logoColor=white)
![Tauri](https://img.shields.io/badge/Tauri-2-24c8db?logo=tauri&logoColor=white)

[English](README.md) · **简体中文**

[下载](#安装) · [快速上手](#快速上手) · [功能](#功能) · [从源码构建](#从源码构建)

<br>

<img src="docs/screenshots/zh-dark-main.png" alt="ProxyX 主界面：上方是抓到的请求列表，选中一条后左侧显示请求头，右侧显示格式化的 JSON 响应" width="100%">

</div>

## 为什么做 ProxyX

常用的几款工具，各有一处需要你将就：

| | ProxyX | Charles | Fiddler Everywhere | Proxyman | mitmproxy |
| --- | :---: | :---: | :---: | :---: | :---: |
| 开源 | ✅ MIT | ❌ | ❌ | ❌ | ✅ MIT |
| 免费 | ✅ | 付费授权 | 订阅制 | 有免费版，完整功能付费 | ✅ |
| 无需登录账号 | ✅ | ✅ | ❌ | ✅ | ✅ |
| 桌面图形界面 | ✅ | ✅ Java Swing | ✅ | ✅ | 终端和网页界面 |
| macOS、Windows、Linux | ✅ | ✅ | ✅ | 以 macOS 为主 | ✅ |
| 界面语言 | English、简体中文 | 英文 | 英文 | 英文 | 英文 |

ProxyX 想补上的正是这个空缺：像 mitmproxy 一样免费开源，同时有一个在高分屏上清晰、
一秒内启动、从不要求登录的桌面界面。

## 功能

- **什么都能抓。** HTTP/1.1、HTTP/2 和 WebSocket；HTTPS 用本机生成的根证书解密。
- **看得舒服。** 请求头、查询参数、带高亮的格式化 JSON、图片预览、二进制十六进制视图，
  以及 WebSocket 消息（支持 `permessage-deflate`）。
- **时间花在哪一目了然。** 每个请求的 DNS、连接、TLS、等待、下载耗时，列表里还有实时瀑布图。
- **用规则改写流量。** 模拟响应、把接口指向本地服务器、增删请求头或响应头、延迟、拦截。
- **重放与分享。** 重新发送、编辑后发送、复制为 cURL、导出 HAR。
- **找得快。** 输入 `status:5xx method:post -analytics`，5 万条会话即时筛选；侧栏按主机分组。
- **两次点击完成配置。** 一个按钮信任证书，一个按钮开启系统代理，关闭时会恢复你原来的代理设置。
- **手机也能调。** 允许局域网连接，把设备的代理指向 ProxyX，在设备上打开
  `http://proxyx.cert` 安装证书。
- **English 与简体中文。** 默认跟随系统语言，可在设置中切换。
- **自动更新。** ProxyX 会到 GitHub 检查带签名的新版本，经你同意后安装。
- **浅色与深色主题。**

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/zh-dark-rules.png" alt="规则对话框，选中了一条模拟响应规则"><p align="center"><sub>规则：模拟、重定向、改写、延迟、拦截</sub></p></td>
    <td width="50%"><img src="docs/screenshots/zh-dark-timing.png" alt="耗时标签页，显示 DNS、连接、TLS、等待和下载各阶段"><p align="center"><sub>每个请求的分阶段耗时</sub></p></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/zh-light-main.png" alt="浅色主题下的 ProxyX"><p align="center"><sub>浅色主题</sub></p></td>
    <td width="50%"><img src="docs/screenshots/zh-dark-update.png" alt="软件更新对话框，正在下载新版本"><p align="center"><sub>应用内更新</sub></p></td>
  </tr>
</table>

<sub>截图中的流量是内置的演示数据（`pnpm dev`），并非真实服务。更新截图里的 0.2.0 也是演示用的版本号。</sub>

## 安装

到 [Releases 页面](https://github.com/amemiya02/ProxyX/releases/latest) 下载最新版本：

| 平台 | 文件 |
| --- | --- |
| macOS（Apple 芯片） | `ProxyX_<版本>_aarch64.dmg` |
| macOS（Intel） | `ProxyX_<版本>_x64.dmg` |
| Windows 10 / 11 | `ProxyX_<版本>_x64-setup.exe`（或 `.msi`） |
| Linux | `.AppImage`、`.deb` 或 `.rpm` |

安装包目前没有使用 Apple 或 Microsoft 的证书签名，首次启动需要多做一步：

- **macOS：** 把 ProxyX 拖进“应用程序”后，执行一次
  `xattr -cr /Applications/ProxyX.app`，然后再打开。
- **Windows：** 在 SmartScreen 提示中选择 **更多信息 → 仍要运行**。

之后 ProxyX 会自行更新。更新包使用项目自己的密钥签名，安装前会先校验。
Linux 上自动更新只适用于 AppImage；`.deb` 和 `.rpm` 请安装新的软件包。

## 快速上手

1. 打开 ProxyX，它会监听 `127.0.0.1:9090`。
2. 点击 **信任证书**，这样才能读取 HTTPS 内容。证书和私钥都在本机生成，不会离开你的电脑。
3. 点击 **系统代理**，让整台电脑的流量经过 ProxyX；也可以只让某个程序走代理：

   ```sh
   curl -x http://127.0.0.1:9090 https://example.com
   ```

请求会实时出现在列表里，选中任意一条即可查看请求和响应。

### 手机和其他设备

1. 在 **设置** 中打开 **允许其他设备连接**。
2. 在设备上把 Wi-Fi 的 HTTP 代理设为 ProxyX 显示的地址。
3. 用设备的浏览器打开 `http://proxyx.cert`，安装证书。

### 有些应用连不上

固定了证书（certificate pinning）的应用会拒绝任何中间代理。右键点击会话，
选择 **不再解密这个主机**，或在设置里填写主机名单，这些连接就会原样通过。

### 筛选语法

| 输入 | 显示 |
| --- | --- |
| `checkout` | URL 中包含 checkout |
| `-analytics` | URL 中不包含 analytics |
| `status:404`、`status:5xx` | 对应状态码的响应 |
| `method:post` | 对应方法的请求 |
| `host:stripe` | 主机名包含 stripe |
| `type:json` | 对应类型的响应 |

多个条件可以组合：`host:api status:5xx -health`。

## 性能

引擎为吞吐量而写，界面为长时间抓包而写。

- 正文直接流式转发。抓包保留的是同一块缓冲区的引用计数切片，
  代理不引入缓冲延迟，也不为每个数据块多做一次拷贝。
- 上游连接使用连接池，并通过 HTTP/2 多路复用。
- 所有叶子证书共用一把密钥，为新主机签发证书只需一次 ECDSA 签名；
  生成好的 TLS 配置会被缓存。
- 会话更新按批送到界面（最多每 24 毫秒一条消息，每个会话只带最新状态），
  列表只渲染可见的行。

在开发机（Apple M2，8 核）上，开启抓包、64 个并发客户端，自带的基准测试结果约为：
纯 HTTP **3.5–4.6 万请求/秒**，解密 HTTPS **3.3–3.9 万请求/秒**（三次运行的范围）。
客户端、代理和源站都在同一台机器上，数字仅供参考，建议自己跑一遍：

```sh
cargo test -p proxyx-core --release -- --ignored --nocapture
```

## 从源码构建

需要：Rust（stable）、Node 22+、pnpm，以及所在平台的
[Tauri 依赖](https://tauri.app/start/prerequisites/)。

```sh
pnpm install
pnpm app        # 以开发模式运行桌面应用
pnpm bundle     # 为当前平台构建安装包
pnpm dev        # 只在浏览器里运行界面，使用模拟流量
```

```sh
cargo test -p proxyx-core      # 单元测试和端到端测试
cargo clippy --workspace --all-targets
pnpm typecheck
```

端到端测试使用真实的 socket：一个只信任 ProxyX 根证书的 TLS 客户端，
经过代理访问本地的 HTTP/1.1、HTTP/2 和 WebSocket 服务器。

### 目录结构

| 路径 | 内容 |
| --- | --- |
| `crates/proxyx-core` | 代理引擎：tokio、hyper、rustls。不依赖 GUI，可作为库使用。 |
| `src-tauri` | 桌面外壳：命令、设置、批量事件流、更新器。 |
| `src` | React 界面。翻译文件在 `src/locales`。 |

### 添加一种语言

复制 `src/locales/en.ts`，翻译其中的值，然后在 `src/lib/i18n.tsx` 中注册。
漏掉的键会被类型检查报出来。

### 发布新版本

先在 `Cargo.toml`、`package.json` 和 `src-tauri/tauri.conf.json` 中写入新版本号，
再推送对应的标签（例如 `v0.2.0`）。这会触发 `.github/workflows/release.yml`：
构建所有平台、为更新包签名，并生成一个 GitHub Release 草稿。
把草稿发布出去之后，已安装的 ProxyX 就会更新到这个版本。

## 已知限制

- 不拦截 HTTP/3（QUIC）；浏览器经过代理时会回退到 HTTP/2。
- 会话只保存在内存中（最多 5 万条或 1 GB 正文，超出后丢弃最旧的），重启后不保留。
- 断点调试和弱网模拟尚未实现。
- 一键信任证书和一键系统代理在 macOS 上实际运行过。
  Windows（`certutil`、注册表）和 Linux（`pkexec`、`gsettings`，仅 GNOME）
  的实现还需要更多测试，欢迎反馈。

## 参与贡献

欢迎提交 Issue 和 Pull Request。提交改动前，请先运行上面列出的测试、
`cargo clippy` 和 `pnpm typecheck`。

## 安全

ProxyX 会创建一个受系统信任的根证书，请像对待密码一样对待它的私钥
（应用数据目录下的 `proxyx-ca.key`）。私钥在本机生成，仅当前用户可读，不会被发送到任何地方。
如果不再使用 ProxyX，请从系统的信任存储中移除这个证书。
报告安全漏洞请使用
[私密漏洞报告](https://github.com/amemiya02/ProxyX/security/advisories/new)，
不要提交公开 Issue。

## 许可证

[MIT](LICENSE)
