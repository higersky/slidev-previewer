# Slidev Packager

[English](README.md) | [简体中文](README.zh-CN.md)

把 Slidev 的构建产物打包成单个 `.slidevdeck` 文件，并用桌面应用预览。

`slidev-pack` 是一个命令行工具，把 `dist` 目录封装成一个归档。`slidev-preview` 是一个小型桌面应用（Tauri 2，系统 WebView），用来打开这些归档，也能自己打包 `dist` 目录，还可以通过 HTTP 把演示文稿共享给局域网里的其他设备。两者共用 `slidev-pack-core`，文件格式及其校验只有一份实现。

```
slidev build  ->  dist/  ->  slidev-pack  ->  deck.slidevdeck  ->  slidev-preview
```

## 为什么需要它

`slidev build` 生成的是一个普通的 SPA：`index.html` 引用 `/assets/...`，路由使用 history 模式（`/2`、`/presenter/`）。直接用 `file://` 打开是不行的，所以平时看一份构建好的演示文稿需要 dev server 或静态服务器。`.slidevdeck` 文件可以通过邮件发送、放进 U 盘或附在 release 里，双击即可打开。

## 安装

**Windows**：从 Releases 页面下载安装器。安装到当前用户的 `%LocalAppData%\Programs\Slidev Preview`，不需要管理员权限。可选任务可以把安装目录加入 `PATH`，以及关联 `.slidevdeck` 文件。

**其他平台**（Windows 上如果愿意也可以）：从源码构建。

### 从源码构建

需要 Rust 1.90 或更新版本，以及 Node `^20.19` 或 `>=22.12`（Vite 8 的要求）。界面由 [Vite](https://vite.dev/) 在编译期打包：`slidev-preview` 的 build script 会运行 `npm run build`，不需要单独的前端构建步骤。

- **Windows**：WebView2 Runtime（Windows 11 自带）
- **macOS**：系统 WebKit
- **Linux**：`webkit2gtk-4.1`、`libsoup-3.0` 和 GTK 3 开发包

```bash
npm install          # 首次构建前，以及 package.json 变更后
cargo build --release
# target/release/slidev-pack
# target/release/slidev-preview
```

必须先跑过 `npm install`。如果 npm 启动失败或打包失败，build script 会指出原因和 `npm install` 这个修法。

### Windows 安装器

需要[从源码构建](#从源码构建)里的 Node 工具链且已跑过 `npm install`，以及 [Inno Setup](https://jrsoftware.org/isdl.php) 7.x。脚本里的 `cargo build --release` 会经由 build script 打包界面。

```powershell
pwsh installer/build-installer.ps1            # cargo build --release，然后 ISCC
pwsh installer/build-installer.ps1 -SkipBuild # 只重新跑 ISCC
```

产物为 `target/installer/slidev-packager-<version>-x64-setup.exe`。版本号从 `Cargo.toml` 读取，`-Version` 可以覆盖。安装器没有代码签名。

## CLI
## 命令行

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

`bundle` 从 `slidev-pack` 所在目录（或 `--viewer` 指定）取 `slidev-preview[.exe]`，把演示文稿和一个 32 字节的尾部记录接在后面。产物是一个普通的可执行文件：双击即可用预览器打开这份演示文稿，无需安装。目标机器需要 WebView2 Runtime（Windows 11 自带）。输出默认为演示文稿旁的 `<deck>.exe`；`--force` 覆盖已有文件。

## 桌面应用

```bash
slidev-preview                          # 打开主窗口
slidev-preview ./q4-review.slidevdeck   # 直接打开一份演示文稿
```

- **打开**一个 `.slidevdeck` 文件，或者把它拖进窗口。拖入文件夹会走打包流程（见**打包 Slidev 项目**）。最近打开过的演示文稿会列在主窗口里。
- **新建 Slidev** 在终端窗口里运行官方脚手架（`pnpm create slidev` 或 `npm init slidev@latest`）。在 `PATH` 里找到 pnpm 或 npm 时才显示这个按钮；脚手架自己的交互提示在终端里完成。
- **打包 Slidev 项目** 选一个文件夹并自动识别：已构建的 `dist`（含 `index.html`）直接打包；Slidev 项目（含 `slides.md`）先用 `<manager> run build` 构建，构建输出实时显示在对话框里。包管理器从 lockfile 读取（`pnpm-lock.yaml`、`yarn.lock`、`bun.lock`、`package-lock.json`），没有 lockfile 时按 pnpm / yarn / bun / npm 的顺序取 `PATH` 上第一个可用的。输出可以是 `.slidevdeck`，也可以是无需预览器即可打开的便携 `.exe`。文件夹也可以直接拖进窗口，同样会打开对话框并填好路径。构建过程中关闭对话框会取消构建。
- 每份演示文稿开一个独立窗口。再次打开同一文件会聚焦已有窗口。
- **演示者窗口**（最近记录的 `...` 菜单，或演示文稿左下角注入的菜单）为同一份演示文稿再开一个 `/presenter/` 窗口。
- **共享**通过 HTTP 提供这份演示文稿，局域网里的手机和其他电脑可以访问。见[共享](#共享)。
- 关闭主窗口会退出应用及所有演示文稿窗口。

应用是单实例的：再次启动（比如双击另一个 `.slidevdeck`）会把参数交给已经在运行的那个实例。

通过文件关联或命令行打开时，只显示演示文稿窗口；最后一个演示文稿窗口关闭后再显示主窗口。

Windows 上主窗口使用自绘标题栏，Windows 11 启用 Mica 材质，Windows 10 回退为不透明背景。macOS 和 Linux 使用系统原生标题栏。

合并后的 `.exe`（见 [`slidev-pack bundle`](#命令行)）以便携模式运行：只打开内嵌的演示文稿，没有主窗口、最近列表、共享和文件关联；**演示者窗口**和**内容语言**设置仍然可用，但语言选择不会被记住。会话数据（解压后的演示文稿和 WebView2 配置）放在系统临时目录下的 `slidev-preview-*` 文件夹里，不写入用户配置目录。退出时在 Windows 允许的范围内删除，崩溃或 WebView2 遗留的部分由下一次便携启动清扫。关闭最后一个演示文稿窗口即退出进程。命令行传入另一个 `.slidevdeck` 时则以普通模式打开那一个。

## 工作原理

预览器不启动 web server。它把归档解压到一个按内容寻址的缓存目录（以文件的 SHA-256 为键），再通过自定义协议把该目录提供给 WebView：

- Linux 和 macOS：`slidev://localhost/`
- Windows：`https://slidev.localhost/`

解压目录就是站点根，绝对资源路径的解析方式与静态服务器一致。没有命中文件的无扩展名路径回退到入口文档，这正是 history 路由需要的。响应带有正确的 MIME 类型并支持 `Range`，视频和音频可以拖动进度。单次响应上限 8 MiB，浏览器会按需请求后续分段。

如果 `index.html` 是用 `--base /sub/` 构建的，窗口会打开 `/sub/`，同一目录也在该前缀下提供。

每个演示文稿窗口按 webview label 映射到自己的站点根，关闭窗口即卸载。

### 演示文稿的语言

浏览器根据文档的 `lang` 选择 CJK 回退字体。Slidev 默认 `lang="en"`，在很多 Linux 系统上会让简体中文显示成日文字形。可以在演示文稿的 frontmatter 里声明语言：

```yaml
---
lang: zh-CN
---
```

或者在预览器设置里覆盖，它会在提供这份演示文稿时改写 `<html lang>`，不改动归档本身。

## 设置

右上角的齿轮按钮（`Ctrl/⌘ + ,`）打开设置页。

- **文件关联**为当前用户注册 `.slidevdeck`。Linux：在 `$XDG_DATA_HOME` 下写入 desktop entry 和 shared-mime-info 定义，并调用 `xdg-mime default`。Windows：`HKCU\Software\Classes`。macOS 上关联必须声明在应用包的 `Info.plist` 里，运行时无法修改。关联指向当前的可执行文件，移动应用后需要重新关联。
- **内容语言**强制指定演示文稿的 `<html lang>`：跟随演示文稿、`zh-CN`、`zh-TW`、`ja` 或 `en`。修改后已打开的窗口会重载。

设置保存在应用配置目录的 `settings.json`。

## 共享

共享是可选的。应用在所有 IPv4 接口上监听一个随机端口，并在"共享中"面板里列出局域网地址；**停止共享**会关闭监听。

命令行方式：

```bash
slidev-preview --share ./q4-review.slidevdeck [--port 8000] [--lang zh-CN]
```

地址会打印到终端，`Ctrl+C` 停止。

分享链接形如 `http://192.168.1.20:52341/?key=<32 位随机十六进制>`。第一次访问会用密钥换取会话 Cookie，并重定向到去掉密钥的同一地址，避免通过 `Referer` 或浏览器历史记录泄露。之后的绝对资源路径请求靠 Cookie 授权。

共享使用明文 HTTP，链接本身就是唯一的凭证。只在可信网络中使用。

## 文件格式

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

### 合并后的 `.exe`

产物依次是预览器程序、演示文稿、32 字节的尾部记录，尾部为小端 `u64`：

```text
<slidev-preview.exe><deck.slidevdeck><magic "SLIDECK1"><version 1><viewer 长度><deck 长度>
```

预览器启动时读取自身文件尾部的记录；Windows 把文件当作普通 PE 映像加载，忽略追加的字节。这也意味着合并产物无法做 Authenticode 签名：签名覆盖整个文件。

## 本地化

所有面向用户的文案都放在 JSON 资源里，代码只引用键：

- `crates/<crate>/locales/en.json`：英文，回退语言。每个键都必须在这里存在。
- `crates/<crate>/locales/zh-CN.json`：简体中文。

占位符写作 `{path}`、`{error}` 这样的形式。语言在启动时根据系统 locale 选择一次（中文系统选 `zh-CN`，其余选英文）。缺失的键回退到英文，再回退到键名。

新增语言：复制 `en.json` 为 `<locale>.json` 并翻译，然后在对应 crate 的 `i18n.rs` 的语言列表里加一行。测试会检查 Rust 源码和界面引用的每个键都存在，并且每种语言都覆盖了全部英文键、占位符集合一致。

## 安全

- 解压时用 `enclosed_name` 校验条目名称并拒绝符号链接，归档无法写到目标目录之外。
- 上限：每个归档 100,000 个文件、解压后 4 GiB。
- 本机预览不打开 TCP 端口。自定义协议只能被应用自己的 WebView 访问。
- 共享监听 `0.0.0.0`，由随机密钥和会话 Cookie 保护。没有 TLS，也没有限速。
- 缓存按内容哈希寻址，先写入临时目录再重命名到位，同一文件不会重复解压。应用启动时只保留近期列表中演示文稿的缓存，其余（已从列表移除的、崩溃遗留的临时目录、旧格式版本）全部删除；被删的演示文稿重新打开时会再次解压。

同一次运行中的所有演示文稿共享同一个 origin，`localStorage` 等站点数据在它们之间互相可见。演示文稿内容按不可信输入处理，在 WebView 中运行的信任级别与浏览器打开网页相同。

## 已知限制

- 没有代码签名。Windows SmartScreen 可能对下载的安装器弹警告。
- 远程资源（字体、视频、嵌入页面）仍需联网。
- 演示者窗口需要手动打开，没有做第二块屏幕的自动排布。
- 媒体以分段方式提供。对超大文件发起不带 `Range` 的请求时，仍会整体读入内存。

## 开发

先跑一次 `npm install`：`cargo test` 会编译 `slidev-preview` 二进制，它的 build script 要用 npm 打包界面。

```bash
cargo test                 # 单元测试和集成测试
cargo test -p slidev-pack-core
cargo fmt --check
cargo clippy --all-targets
```

`tests/gui/test_share.py` 在真实的 WebView 里走一遍共享流程。它需要 debug 构建（`cargo build -p slidev-preview`）、`PATH` 里的 `tauri-driver`，以及版本匹配的 `msedgedriver`（不在 `PATH` 上时用 `--native-driver` 传入路径）。只能在 Windows 上运行，并且会读写真实的 `recents.json`，脚本会先备份、结束后恢复。

## 仓库结构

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
