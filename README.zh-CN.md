# TimerLab 8051

**定时 1 毫秒，为什么从 `0xFC18` 开始数？** · [English](README.md)

给一颗经典 8051 选定时器初值。输入晶振频率和目标，看看 Rust 命令行程序怎样挑出方案，再把排在第一位的方案生成 C51 代码。

## 顺着 1 毫秒算一遍

装好稳定版 Rust 和 Cargo，在仓库根目录执行下面的命令。

```sh
cargo run --locked -- 12 period-ms 1
```

第一组候选中应当能看到这两行。

```text
candidate=1 classic_mode=1 counts=1000 repeats=1 TH=0xFC TL=0x18
period_seconds=1/1000 frequency_hz=1000 error_sign=Equal error_ppm_magnitude=0
```

12 MHz 晶振经过 12 分频，每微秒计数一次。要等 1 毫秒，就要数 1,000 次。16 位计数器向上数到 65,536 时溢出。往回推 1,000 次，初值就是 64,536，写成十六进制为 `0xFC18`。

```sh
cargo run --locked -- 12 period-ms 1 --init
```

看看初始化代码里的 TH0 和 TL0，分别是 `0xFC` 和 `0x18`。若把最后一位改成 9，就只剩 999 次计数了。[这个测试](crates/cli/tests/worked_examples.rs)会从生成的代码里读回这两个字节，再把计数算一遍。

## 再试两个容易算错的例子

| 放在 `--` 后面的参数 | 排名第一的结果 | 原因 |
|---|---|---|
| `12 period-ms 0.25` | 模式 2，250 次，TH0 和 TL0 均为 `0x06` | 两种模式都能命中目标，自动重装优先。 |
| `12 frequency-hz 410000` | 模式 2，3 次 | 理想周期约为 2.44 次计数。四舍五入取 2 次得到 500 kHz，取 3 次约为 333.33 kHz，后者更接近目标频率。 |

第二个例子用来检验排序。CPU 在该频率下能否处理完中断，还需要另行验证。

## 参数说明

```text
timerlab-cli CLOCK_MHZ (period-ms|frequency-hz|square-hz) TARGET [MAX_REPEATS]
             [--init | --example (counted|coalesced)]
```

- 晶振频率以 MHz 输入，目标值使用十进制正数。`MAX_REPEATS` 默认为 1，最多允许一次事件由 4,096 次溢出累积而成。
- `--init` 把 C 初始化代码写到标准输出，方案和警告写到标准错误。初始化后所选定时器停在初值，全局中断开关保持原状。
- `--example counted` 生成带饱和计数的完整事件示例，`--example coalesced` 把多个待处理事件合成一个标志。方波目标只支持计算和初始化。
- 命令行以经典 Timer 0、晶振 12 分频、模式 1 和模式 2 为范围。库中另有独立的[模式 3 双路](crates/core/src/split.rs)与 [UART](crates/core/src/uart.rs) 接口。

## 复现检查

```sh
cargo test --workspace --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
```

首次构建需要 [Cargo.lock](Cargo.lock) 列出的依赖，缓存后即可离线编译和测试。Rust 测试覆盖[分数计算](crates/core/src/ratio.rs)、[方案排序](crates/core/src/timer.rs)、[代码生成](crates/codegen/src/lib.rs)和命令行行为，无需开发板和 C51 编译器。

**测量边界**　程序给出标称时间。晶振误差、中断延迟、软件重装耗时和未及时响应的溢出都会影响实测效果。生成的 C 代码采用 Keil C51 的 `REG51.H` 接口，编译需自行准备相应工具。本版没有实板测量结论。

## 一起改进

维护者可投入的时间有限，会借助 AI 工具按需维护，不定期重构。维护者会尽量审阅并合并符合项目范围、易于验证的改进。回复和发布没有固定时间，也无法保证每个 PR 都会合并。

欢迎提交问题和 Pull Request。报告计算差异时，请附上输入命令、预期寄存器值和实际输出。若有实测数据，也请列出具体芯片、时钟和测量方式。

由田秉卓维护，开发、测试和文档有 Codex 等 AI 工具参与。本仓保留 TimerLab 经典定时器的计算路径，版本号与桌面应用分开维护。

[Apache-2.0 许可](LICENSE) · [来源说明](NOTICE)
