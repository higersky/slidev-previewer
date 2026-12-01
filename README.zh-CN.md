# Slidev Previewer

[English](README.md) | [简体中文](README.zh-CN.md)

把 Slidev 的构建产物打包成单个 `.slidevdeck` 文件，并用桌面应用预览。

`slidev-pack` 是命令行工具，把 `dist` 目录封装成一个归档。`slidev-preview` 是桌面应用（Tauri 2，系统 WebView），用来打开这些归档、自己打包项目，并通过 HTTP 把演示文稿共享到局域网。两者共用 `slidev-pack-core`。

```
slidev build  ->  dist/  ->  slidev-pack  ->  deck.slidevdeck  ->  slidev-preview
```

- [快速开始](#快速开始)
- [使用](#使用)
  - [命令行](#命令行)
  - [桌面应用](#桌面应用)
- [工作原理](#工作原理)
- [参考](#参考)
  - [文件格式](#文件格式)
  - [安全](#安全)
  - [已知限制](#已知限制)
- [参与开发](#参与开发)

## 快速开始

`slidev build` 生成的是一个 SPA，资源路径是绝对的，路由用 history 模式，`file://` 打不开，只能靠服务器看。`.slidevdeck` 文件可以邮件发送、放进 U 盘或附在 release 里，双击即可打开。

### 安装

**Windows**：从 Releases 页面下载安装器。安装到当前用户的 `%LocalAppData%\Programs\Slidev Previewer`，不需要管理员权限。可选任务可以把安装目录加入 `PATH`，以及关联 `.slidevdeck` 文件。

#### 从源码构建

需要 Rust 1.90 或更新版本，以及 Node `^20.19` 或 `>=22.12`（Vite 8 的要求）。`slidev-preview` 的 build script 会用 [Vite](https://vite.dev/) 打包界面，不需要单独的前端构建步骤。

- **Windows**：WebView2 Runtime（Windows 11 自带）
- **macOS**：系统 WebKit
- **Linux**：`webkit2gtk-4.1`、`libsoup-3.0` 和 GTK 3 开发包

```bash
npm install          # 首次构建前，以及 package.json 变更后
cargo build --release
# target/release/slidev-pack
# target/release/slidev-preview
```

#### Windows 安装器

需要[从源码构建](#从源码构建)的工具链且已跑过 `npm install`，以及 [Inno Setup](https://jrsoftware.org/isdl.php) 7.x。

```powershell
pwsh installer/build-installer.ps1            # cargo build --release，然后 ISCC
pwsh installer/build-installer.ps1 -SkipBuild # 只重新跑 ISCC
```

产物为 `target/installer/slidev-previewer-<version>-x64-setup.exe`。版本号默认取自 `Cargo.toml`，`-Version` 可覆盖。安装器没有代码签名。

## 使用

### 命令行

```bash
# 打包。默认输出到 <项目>/<项目名>.slidevdeck
slidev-pack pack ./my-deck/dist

# 指定输出路径和标题
slidev-pack pack ./my-deck/dist -o ./q4-review.slidevdeck --title "Q4 Review"

# 覆盖已有文件
slidev-pack pack ./my-deck/dist --force

# 查看归档信息
slidev-pack info q4-review.slidevdeck
slidev-pack info q4-review.slidevdeck --json

# 解包（默认输出到与文件同名的目录）
slidev-pack unpack q4-review.slidevdeck -o ./out

# 把演示文稿和预览器合并成一个可直接携带的 .exe
slidev-pack bundle q4-review.slidevdeck            # -> q4-review.exe
slidev-pack bundle q4-review.slidevdeck -o "Q4 Review.exe" --viewer path/to/slidev-preview.exe
```

`pack` 要求源目录里有 `index.html`，并拒绝把归档写进同一个目录。`unpack` 默认拒绝非空的目标目录，加 `--force` 可覆盖。

`bundle` 从 `slidev-pack` 所在目录（或 `--viewer` 指定）取 `slidev-preview[.exe]`，把演示文稿和一个 32 字节的尾部记录接在后面。产物是一个普通的可执行文件，目标机器有 WebView2 Runtime（Windows 11 自带）即可双击打开，无需安装预览器。输出默认为演示文稿旁的 `<deck>.exe`；`--force` 覆盖。

### 桌面应用

```bash
slidev-preview                          # 打开主窗口
slidev-preview ./q4-review.slidevdeck   # 直接打开一份演示文稿
```

- **打开**一个 `.slidevdeck` 文件，或者把它拖进窗口。最近打开过的演示文稿会列在主窗口里。
- **新建 Slidev** 在终端窗口里运行官方脚手架（`pnpm create slidev` 或 `npm init slidev@latest`）。`PATH` 里有 pnpm 或 npm 时才显示这个按钮。
- **打包 Slidev 项目** 选一个文件夹，或者把文件夹拖进窗口。已构建的 `dist`（含 `index.html`）直接打包；Slidev 项目（含 `slides.md`）先构建，包管理器从 lockfile 判断，没有 lockfile 时取 `PATH` 上第一个可用的（pnpm、yarn、bun、npm 的顺序）。构建日志显示在对话框里，关闭对话框即取消构建。输出为 `.slidevdeck` 或便携 `.exe`。
- 每份演示文稿开一个独立窗口。再次打开同一文件会聚焦已有窗口。
- **演示者窗口**（最近记录的 `...` 菜单，或演示文稿左下角注入的菜单）为同一份演示文稿再开一个 `/presenter/` 窗口。
- **共享**通过 HTTP 提供这份演示文稿，局域网里的手机和其他电脑可以访问。见[共享](#共享)。
- 关闭主窗口会退出应用及所有演示文稿窗口。

应用是单实例的：再次启动，比如双击另一个 `.slidevdeck`，会把参数交给已经在运行的实例。

通过文件关联或命令行打开时，只显示演示文稿窗口；最后一个演示文稿窗口关闭后再显示主窗口。

合并后的 `.exe`（见 [`slidev-pack bundle`](#命令行)）以便携模式运行：只打开内嵌的演示文稿，没有主窗口、最近列表、共享和文件关联；演示者窗口和内容语言仍可用。解压后的演示文稿和 WebView2 配置放在系统临时目录下的 `slidev-preview-*` 文件夹里，退出时在 Windows 允许的范围内删除，遗留的部分由下一次便携启动清扫。关闭最后一个演示文稿窗口即退出进程。命令行传入另一个 `.slidevdeck` 时则以普通模式打开。

#### 设置

右上角的齿轮按钮（`Ctrl/⌘ + ,`）打开设置页。

- **文件关联**为当前用户注册 `.slidevdeck`（Linux：desktop entry 和 shared-mime-info 定义；Windows：`HKCU\Software\Classes`）。macOS 必须在应用包的 `Info.plist` 里声明，运行时无法修改。关联指向当前的可执行文件，移动应用后需要重新关联。
- **内容语言**强制指定演示文稿的 `<html lang>`：跟随演示文稿、`zh-CN`、`zh-TW`、`ja` 或 `en`。修改后已打开的窗口会重载。

设置保存在应用配置目录的 `settings.json`。

#### 共享

共享是可选的。应用在所有 IPv4 接口上监听一个随机端口，并在"共享中"面板里列出局域网地址；**停止共享**会关闭监听。

命令行方式：

```bash
slidev-preview --share ./q4-review.slidevdeck [--port 8000] [--lang zh-CN]
```

地址会打印到终端，`Ctrl+C` 停止。

分享链接形如 `http://192.168.1.20:52341/?key=<32 位随机十六进制>`。第一次访问会用密钥换取会话 Cookie，并重定向到去掉密钥的同一地址，不会通过 `Referer` 或浏览器历史记录泄露。

共享使用明文 HTTP，链接本身就是唯一的凭证。只在可信网络中使用。

## 工作原理

### 提供演示文稿

本机预览不启动 web server。预览器把归档解压到一个按内容寻址的缓存目录（以文件的 SHA-256 为键），再通过自定义协议把该目录提供给 WebView：

- Linux 和 macOS：`slidev://localhost/`
- Windows：`https://slidev.localhost/`

解压目录就是站点根，绝对资源路径的解析方式与静态服务器一致；没有命中文件的无扩展名路径回退到入口文档，供 history 路由使用。响应带有 MIME 类型并支持 `Range`；单次响应上限 8 MiB。

如果 `index.html` 是用 `--base /sub/` 构建的，窗口会打开 `/sub/`，同一目录也在该前缀下提供。

每个演示文稿窗口按 webview label 映射到自己的站点根，关闭窗口即卸载。

### 演示文稿的语言

浏览器根据文档的 `lang` 选择 CJK 回退字体。Slidev 默认 `lang="en"`，在很多 Linux 系统上会让简体中文显示成日文字形。在演示文稿的 frontmatter 里声明语言：

```yaml
---
lang: zh-CN
---
```

或在预览器设置里覆盖，这会在提供时改写 `<html lang>`，不改动归档本身。

## 参考

### 文件格式

`.slidevdeck` 是一个 ZIP 归档，任何解压工具都能打开。唯一的附加内容是根目录下的 `slidev-pack.json`：

```json
{
  "format": "slidev-deck",
  "version": 1,
  "entry": "index.html",
  "title": "Q4 Review",
  "packed_at": "2026-10-23T06:55:00.119964614Z",
  "packager": "slidev-pack 0.1.0"
}
```

| 字段 | 说明 |
| --- | --- |
| `format` | 固定为 `slidev-deck` |
| `version` | 格式版本。比当前工具新的归档会被拒绝。 |
| `entry` | 入口文档，相对于归档根目录。不允许 `..`。 |
| `title` | 可选。省略时从 `index.html` 的 `<title>` 推断。 |
| `packed_at` | 打包时间，RFC 3339 |
| `packager` | 产出工具及版本 |

没有清单的普通 ZIP 也可以预览，入口按 `index.html` 处理。

#### 合并后的 `.exe`

产物依次是预览器程序、演示文稿、32 字节的尾部记录，尾部为小端 `u64`：

```text
<slidev-preview.exe><deck.slidevdeck><magic "SLIDECK1"><version 1><viewer 长度><deck 长度>
```

预览器启动时读取自身文件尾部的记录；Windows 把文件当作普通 PE 映像加载，忽略追加的字节。这也意味着合并产物无法做 Authenticode 签名：签名覆盖整个文件。

### 本地化

面向用户的文案放在 JSON 资源里，代码只引用键：

- `crates/<crate>/locales/en.json`：英文，回退语言。每个键都必须在这里存在。
- `crates/<crate>/locales/zh-CN.json`：简体中文。

占位符写作 `{path}`、`{error}`。语言在启动时根据系统 locale 选择。缺失的键回退到英文，再回退到键名。

新增语言：复制 `en.json` 为 `<locale>.json` 并翻译，在对应 crate 的 `i18n.rs` 的语言列表里加一行。测试会检查每个引用的键都存在，并且每种语言都覆盖全部英文键、占位符一致。

### 安全

- 解压时用 `enclosed_name` 校验条目名称并拒绝符号链接，归档无法写到目标目录之外。
- 上限：每个归档 100,000 个文件、解压后 4 GiB。
- 本机预览不打开 TCP 端口。自定义协议只能被应用自己的 WebView 访问。
- 共享监听 `0.0.0.0`，由随机密钥和会话 Cookie 保护。没有 TLS，也没有限速。
- 缓存按内容哈希寻址，先写入临时目录再重命名到位。应用启动时只保留近期列表中演示文稿的缓存，其余全部删除，重新打开时再解压。

同一次运行中的所有演示文稿共享同一个 origin，`localStorage` 在它们之间互相可见。演示文稿内容的信任级别与浏览器打开的网页相同。

### 已知限制

- 没有代码签名。Windows SmartScreen 可能对下载的安装器弹警告。
- 远程资源（字体、视频、嵌入页面）仍需联网。
- 演示者窗口需要手动打开，没有做第二块屏幕的自动排布。
- 不带 `Range` 请求超大文件时会整体读入内存。

## 参与开发

### 开发

先跑一次 `npm install`；`cargo test` 会通过 `slidev-preview` 的 build script 打包界面。

```bash
cargo test                 # 单元测试和集成测试
cargo test -p slidev-pack-core
cargo fmt --check
cargo clippy --all-targets
```

`tests/gui/test_share.py` 在真实的 WebView 里走一遍共享流程。需要 debug 构建、`PATH` 里的 `tauri-driver`，以及版本匹配的 `msedgedriver`（不在 `PATH` 上时用 `--native-driver` 传入）。仅限 Windows；会备份并恢复真实的 `recents.json`。

### 仓库结构

```
crates/slidev-pack-core    归档格式、打包、解包、消息目录
crates/slidev-pack-cli     slidev-pack 可执行文件
crates/slidev-preview      桌面应用
src/                      界面源码，每个组件一个 ES module，打包到 dist/
installer/                Windows 安装器脚本
tests/gui/                基于 WebDriver 的 GUI 测试
```

## 许可证

Apache-2.0，见 [LICENSE](LICENSE)。
