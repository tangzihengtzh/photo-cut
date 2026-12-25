# PhotoCut CLI v1

命令行工具和桌面版共用标记文件。CLI 无需启动桌面、连接服务或安装 WebView2。适合 Agent 通过进程参数、标准输入和退出码调用。执行前可用 `capabilities` 获取格式和坐标约定，用 `--help` 或子命令的 `--help` 查看参数。

## 用随包样图跑通流程

在解压后的目录打开 PowerShell。如果从源码根目录运行，把第一行的可执行文件路径换成 `.\target\release\photo-cut-cli.exe`。

```powershell
$pc = '.\photo-cut-cli.exe'
& $pc inspect 'examples/field-notes.png' --pretty
& $pc apply --input 'examples/marks.json' --dry-run
& $pc apply --input 'examples/marks.json'
& $pc preview 'examples/field-notes.png' -o 'out/check.png'
& $pc export 'examples' -r --only-marked -f webp -o 'out' --start 100
```

示例会生成一份与原图关联的 JSON、922 × 608 的 PNG 预览和一张名为 `100.webp` 的图片。重复运行时预览目标必须换名，批量导出会自动避开同名文件。用桌面版打开样图即可继续拖动四个角。

## 命令

| 命令 | 用途及约定 |
| --- | --- |
| `capabilities` | 读取程序版本、数据版本、点序、格式和退出码 |
| `scan PATH... [-r] [--verify]` | 默认只扫目录、文件名和关联记录。加 `--verify` 逐张解码、核对原图并返回尺寸 |
| `inspect IMAGE` | 返回 `source`、`sidecar`、`recipe` 和 `output_size`。标记未完成时输出尺寸为 null |
| `mark IMAGE --points "x,y x,y ..."` | 写入 1 至 4 个点，可用 `--normalized` 指定相对坐标。可单独或同时传 `--starred true`、`--starred false` |
| `clear IMAGE` | 清空角点，保留收藏和关联信息 |
| `apply [-i FILE]` | 从 UTF-8 JSON 数组逐项写入不同的标记。缺省或 `-i -` 从 stdin 读取 |
| `sync SOURCE PATH... [-r] [--overwrite]` | 将模板的完整四角按比例复制到目标。默认跳过模板本身及已有角点的文件。加 `--overwrite` 会替换目标已存角点 |
| `preview IMAGE -o FILE.png` | 输出最长边不超过 1600 像素的预览。允许使用临时 `--points` 和 `--normalized`，不会改标记。目标已存在时拒绝写入 |
| `export PATH... [-r] [-o DIR] [-f FORMAT]` | 批量导出，自动创建目录。缺省在各自原图旁生成 `原名_cut.jpg`。已有目标自动添加 ` (1)` 等后缀 |

`PATH...` 可以同时指定文件和目录。默认只读指定目录的直接子文件，`-r` 递归扫描。路径按操作系统的路径顺序排序并去重。脚本如果需要完全指定编号顺序，可逐张调用 export 并明确指定 `--start`。

- `--pretty` 缩进输出。全局 `--dry-run` 校验输入并返回计划，不创建目录或写文件。试运行不能保证执行时的可写性、可用空间或最终文件名。
- `mark` 和 `clear` 接受 `--expect-crc32 HEX`。建议先从 inspect 读取 `data.source.crc32`，对照后再保存。
- `export` 可选 `--only-starred`、`--only-marked`、`--start 1`、`--quality 95`。JPEG 质量范围是 1 至 100，默认 95。输出格式可选 `jpg`、`png`、`webp`、`tiff`、`bmp`、`gif`、`tga`、`qoi`。
- 无标记图片默认按原尺寸转格式。1 至 3 个点属于未完成标记，导出时按 `partial` 跳过。损坏的标记会计入失败。每项独立写入，后续失败不会回滚已完成项。
- 建议将输出目录放在输入目录之外。一次批次启动时先列出所有输入文件，后续再次扫描会包含以前生成的图片。

## 角点与批量输入

标记顺序是左上、左下、右下、右上。默认坐标是应用 EXIF 方向后的原图像素中心。`--normalized` 将 X 和 Y 分别乘以宽减一与高减一，数值范围是 0 到 1。仅用于预览的临时点也遵循同一约定。

```powershell
& $pc mark 'a.jpg' --normalized --points "0.1,0.1 0.1,0.9 0.9,0.9 0.9,0.1" --starred true
& $pc sync 'a.jpg' 'D:\相册' -r --dry-run
& $pc export 'D:\相册' -r -o 'D:\成片' --only-marked -f png
```

[apply 输入规范](changes.schema.json) 与原图旁的持久化 JSON 用途不同。输入清单中的相对路径按进程工作目录解析。省略 `points` 保持原标记，空数组清空标记，省略 `starred` 保持收藏。可通过标准输入传递多张图的数据。

```json
[
  {
    "path": "a.jpg",
    "normalized": true,
    "points": [
      { "x": 0.1, "y": 0.1 },
      { "x": 0.1, "y": 0.9 },
      { "x": 0.9, "y": 0.9 },
      { "x": 0.9, "y": 0.1 }
    ]
  },
  { "path": "b.png", "starred": true }
]
```

## 返回协议

除了帮助和版本信息，stdout 每次返回一个 UTF-8 JSON 对象。程序通过 `schema_version` 标记协议版本。正常执行返回 `ok`、`dry_run` 和 `data`，命令级错误返回 `ok: false` 和 `error`。批次的 `data` 提供 `succeeded`、`failed`、`skipped` 计数以及 `results`、`errors`、`skips` 明细。建议先读 JSON 再据退出码决定是否重试。

| 退出码 | 语义 |
| --- | --- |
| 0 | 成功。允许按策略跳过，要求有产出时还需检查 succeeded |
| 1 | 单张处理、清单解析、命令级读写或校验失败 |
| 2 | 参数或命令格式错误 |
| 3 | 批次有失败项，已继续处理其他输入 |

下面的 Python 示例可直接从便携包目录运行。它读取当前原图校验值，用标准输入提交清单，然后只导出已标记图片。

```python
from pathlib import Path
import json
import subprocess

pc = Path("photo-cut-cli.exe").resolve()

def invoke(*args, data=None):
    result = subprocess.run(
        [str(pc), *args],
        input=json.dumps(data).encode("utf-8") if data is not None else None,
        capture_output=True,
    )
    report = json.loads(result.stdout)
    if result.returncode or not report["ok"]:
        raise RuntimeError(report)
    return report["data"]

edits = json.loads(Path("examples/marks.json").read_text(encoding="utf-8"))
photo = invoke("inspect", edits[0]["path"])
if photo["source"]["crc32"] != edits[0]["expect_crc32"]:
    raise ValueError("示例图片已改变")
invoke("apply", data=edits)
batch = invoke("export", "examples", "--only-marked", "-f", "png", "-o", "out")
print(batch["results"])
```
