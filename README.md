# PhotoCut v1.1

[下载 Windows x64 便携包](https://github.com/tangzihengtzh/photo-cut/releases/download/v1.1/PhotoCut-v1.1-win-x64.zip) · [查看发布说明](https://github.com/tangzihengtzh/photo-cut/releases/tag/v1.1) · [CLI 手册](docs/CLI.md)

PhotoCut 是一款本地四点透视矫正和批量选片工具。可以整理翻拍的相片、票据、书页和海报。桌面版与命令行版共用 Rust 图像处理和标记存储模块。

| 标记前的测试图 | 按示例标记导出的结果 |
| --- | --- |
| ![原图](examples/field-notes.png) | ![矫正后](docs/corrected.png) |

## 开始使用

Windows x64 便携包解压到可写目录后，运行 `photo-cut.exe`。桌面版通过系统 WebView2 在本地渲染内嵌界面。命令行版 `photo-cut-cli.exe` 可单独运行，不启动窗口。两个程序都不需要 OpenCV、原版 DLL 或 Node.js 运行环境。

1. 拖入照片、文件夹或混合选择的多项资源。导入菜单可切换是否读取子文件夹。也可以用 `photo-cut.exe "D:\相册"` 启动。
2. 在资源库按文件名搜索，或切换文件夹、收藏、已矫正和待矫正。双击照片进入编辑，用底部胶片栏切图。
3. 延续原版顺序，从**左上 → 左下 → 右下 → 右上**标记。四点应组成凸四边形。拖动圆点或输入像素坐标微调。选「贴合全图」可快速放好四个初始点。
4. 标记和收藏自动保存。点右边的效果图或按 P 放大预览。需要批量复用同一构图时，勾选其他照片，点「同步到所选照片」。同步会按目标宽高换算位置，确认后替换目标的已有角点，保留各自的收藏状态。
5. 点击「导出」选择当前图、选中照片、筛选结果或其中已矫正的照片。可选择格式、JPEG 质量、输出目录和连续编号。未标点照片按原尺寸转格式，标到一半的照片会跳过。已有文件会自动追加序号。导出可以中止，已经导出的文件会保留。

当照片很多时，建议将导出目录设在输入树之外，避免下次递归导入时把输出副本一起读入。

### 常用快捷键

| 按键 | 操作 |
| --- | --- |
| Ctrl + O / Ctrl + E | 导入照片 / 导出 |
| Ctrl + 单击 / Shift + 单击 | 多选 / 连选 |
| Ctrl + A | 全选当前筛选结果 |
| ← / → | 上一张 / 下一张 |
| F / G / P | 收藏 / 三分线 / 预览 |
| 滚轮 / 空格拖动 | 缩放 / 平移 |
| 0 / 1 | 适应窗口 / 实际大小 |
| Ctrl + Z / Ctrl + Y | 撤销 / 重做 |
| Ctrl + S | 立即保存标记或重试 |
| Esc / ? | 退出预览或回到资源库 / 快捷键说明 |

## 照片与标记

每张有编辑记录的照片旁都有独立的 UTF-8 JSON。比如 `旅行.jpg` 对应 `旅行.jpg.photocut.json`，`旅行.png` 对应 `旅行.png.photocut.json`。仅浏览照片不会创建标记文件。原图目录需要有写入权限。

- 保存 0 到 4 个点、收藏状态、原始文件名、字节数、CRC32、方向校正后的尺寸、坐标约定和版本。即使只点了一两个角也能继续编辑。
- 坐标原点位于按 EXIF 方向摆正后的左上像素中心。X 向右，Y 向下。右下角坐标为 `(width - 1, height - 1)`。屏幕缩放不改变坐标。
- 点满四角后按上下边中的较长者确定宽度，按左右边中的较长者确定高度。长度取整后加一以保留端点。按逆透视映射做双线性采样，预览和导出使用相同的几何变换。
- 关闭后重新导入同一个目录即可读取标记。移动时让原图和 JSON 一起移动，保留原文件名。资源列表、多选和撤销历史仅保留在本次会话中。
- 如果照片内容变了、标记损坏或版本不兼容，程序会保护原有记录并提示异常。其他进程先修改标记时，返回编辑页点击「保存失败 · 处理」可重新载入磁盘版本。重新载入会放弃本图尚未保存的修改。
- CRC32 用来识别常见的文件替换。自动化流程应避免两个写入者同时编辑同一个文件。

## 支持范围

| 方向 | 文件类型 |
| --- | --- |
| 导入 | JPEG / JFIF、PNG、WebP、TIFF、BMP、GIF、ICO、TGA、PBM、PGM、PPM、PAM、QOI |
| 导出 | JPEG、PNG、无损 WebP、TIFF、BMP、单帧 GIF、TGA、QOI |

当前处理静态图，动画及多页文件仅读取首帧或首页。输出按 8 位通道编码，不复制原始 EXIF、ICC 等元数据。JPEG 的透明区域合成到白底。暂无 RAW、HEIC 和 AVIF 解码。源文件限制为 512 MiB、单边 100,000 像素、总计 1.2 亿像素。矫正输出上限也是 1.2 亿像素。

## 自动化

[CLI 手册](docs/CLI.md) 包含命令、JSON 协议、退出码和批量写入示例。随包提供 [标记清单](examples/marks.json) 与 [JSON Schema](docs/changes.schema.json)。

## 从源码构建

Windows x64 使用 Rust stable MSVC、Visual Studio C++ 生成工具和 Windows SDK。仓库根目录为新的 Cargo 工程。原始 C++ 和 WPF 项目保留在 `photo_cut/`、`photo_cut_wpf2/`，不参与新版构建。

```powershell
cargo build --release --locked
cargo test --release --locked
cargo clippy --release --all-targets --locked -- -D warnings
```

只需要无界面的 CLI 时可以关闭桌面依赖。

```powershell
cargo build --release --locked --no-default-features --bin photo-cut-cli
```

可选的界面逻辑测试使用 Node.js 和 jsdom。它在内存中运行，不启动桌面窗口。

```powershell
npm ci --prefix tests
npm test --prefix tests
```
