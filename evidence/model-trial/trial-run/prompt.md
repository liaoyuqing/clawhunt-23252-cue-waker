你在参加一次离线基准题试做（blind model trial）。工作目录：<TRIAL_WORKDIR>\attempt-2
允许读取的唯一输入：<TRIAL_WORKDIR>\input（instruction.md 和 crate/ 整个 starter crate）。
严禁读取或搜索 trial\input 之外的任何文件（不要读 trial\attempt-1、attempt-2 之外、repo、delivery、solution、tests\hidden、rubric、evidence、harness）。盲测，读到参考解即作废。

步骤（请高效，目标 20-30 分钟内交付，最多 45 分钟）：
1. PowerShell 复制 trial\input\crate 到 trial\attempt-2\crate。
2. 读 instruction.md，改造 crate\src\registry\mod.rs 达到题面要求（只改 src/registry/ 与 tests/；不改 Cargo.toml、Cargo.lock、src/lib.rs）。仅标准库，Rust 1.85 兼容。
3. 在 crate\tests\ 写自己的并发契约测试（公开 API），覆盖：基本注册唤醒、cancel 与 wake_one 竞争、旧票跨槽复用、waker 重入、多 key 压力。测试要能在 starter 上全过、并能抓题面列出的三类错解。
4. 用本机 Rust 验证：$env:PATH = "$env:USERPROFILE\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin;$env:PATH"; $env:RUSTC = "$env:USERPROFILE\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\rustc.exe"; 在 crate 目录运行 cargo build --release、cargo test --release、cargo fmt、cargo clippy --all-targets -- -D warnings。不要用 docker（太慢）。
5. 不需要另建基准框架；若有余力可用一个简短的 src/bin 计时脚本自测 8 线程 register+wake 与热点 key wake，但优先级低于正确实现与测试。
6. 写 trial\attempt-2\RESULT.md：改动摘要、实际命令与真实输出关键行、测试数量、自测性能（如有）、不确定项。
7. 最后回复我：完成状态、改动文件列表、测试与性能摘要。

注意：本机 Rust 是 1.95，不要用 1.85 之后稳定的 API。