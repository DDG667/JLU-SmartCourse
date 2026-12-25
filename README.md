# JLU SmartCourse v2.0 — 吉林大学智能选课抢课软件（Rust 原生版）

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-eframe%20%2F%20tokio-7aa2f7.svg)](https://github.com/DDG667/JLU-SmartCourse)

基于 **Rust + egui/eframe + Tokio + reqwest (rustls)** 重构的高性能原生桌面 GUI 软件，采用 **现代安卓 Material Design 3（Material You）交互设计 + Tokyo Night 暗色配色**，单二进制极速启动，零 Python/运行时依赖，支持 **Windows & Linux** 双端原生运行。

仓库地址：https://github.com/DDG667/JLU-SmartCourse

## 核心亮点

- **性能跃升**：全异步 **Tokio** 多线程并发抢课引擎、`u64` 位掩码 **O(1)** 周次冲突检测、编译期正则解析 `YPSJDD`（完整兼容 `第3节-第4节` 与 `第1-2节` 等格式）、原生分支定界求解器（毫秒级给出 Top-5 最优无冲突选课方案）、`rustls-tls` 零 OpenSSL 依赖连接池。
- **现代安卓 Material 3 + Tokyo Night UI**：
  - 完整 Tokyo Night 色板（`#1a1b26` 画布、`#16161e` 导航栏、`#1f2335` 圆角卡片、`#7aa2f7` 主蓝、`#bb9af7` 紫、`#7dcfff` 青、`#9ece6a` 绿、`#e0af68` 琥珀、`#f7768e` 珊瑚红）。
  - 左侧 M3 **Navigation Rail**（自绘矢量图标 + 圆角胶囊指示器 + **Extended FAB** 一键开抢/停止 + 底部统计卡片）、顶部 **M3 Top App Bar**（头像徽章、轮次胶囊、服务器时钟芯片）。
  - 自定义绘制安卓风格 **Toggle Switch**、**Filter Chips**、**Segmented Button**（开抢突击 / 捡漏挂机、学号密码 / 浏览器 Token）、**Floating Snackbar**。
  - **Android Google Calendar 风格周课表**：圆角课程块 + 左侧 `3px` 色条 + 冲突红色叠层 + 右侧 Side Sheet 详情与冲突矩阵。
- **安全保存账号密码**：
  - 支持「记住学号」与「保存密码（本地加密）」独立开关，密码使用 **AES-256-ECB + PKCS7 + 16 字节随机盐前缀** 加密存储在用户数据目录（随机密钥保存于 `.keystore`，Unix 下强制 `0o600` 权限）。
  - 支持密码显隐切换；关闭开关时立即清除本地密文。
- **解决全部选课痛点**：
  1. 无限本地抢课清单（原子 JSON 持久化）+ **直选通道**（无需占用官网收藏名额）+ 收藏通道与一键同步。
  2. 全分类课程搜索（`ALLKC`/`TJKC`/`XGKC`/`FANKC`/`FAWKC`/`TYKC`/`CXKC`）+ 实时双维度冲突徽章（与已选冲突 / 清单互冲），长排课文本自动折叠并支持悬浮查看完整时间。
  3. 清单内部两两互冲检测、冲突组分析、同课程号不同教学班重复检测、精确单双周/分段周/节次解析。
  4. **一键智能无冲突组合求解器**（按优先级权重 / 总学分最高，一键应用）。
  5. 多通道并发抢课 + 开抢/捡漏运行中实时切换 + `301` 自动确认 + 服务器时钟对齐定时准点开抢 + **抢到高优先级后动态剪枝自动跳过冲突备选**。
  6. 学号密码 AES-ECB 验证码登录 + **浏览器辅助登录（Token 导入）** + 零风险 **离线模拟演练模式**。

## 运行与打包

```bash
# 运行测试
cargo test

# 开发运行
cargo run --release

# 打包 Linux 安装包
bash scripts/build_linux.sh

# 在 Linux 上直接交叉编译 Windows .exe
cargo build --release --target x86_64-pc-windows-gnu
```

Windows 本地打包（PowerShell）：

```powershell
.\scripts\build_windows.ps1
```

## 开源协议

本项目采用 **[GNU General Public License v3.0 or later (GPL-3.0-or-later)](LICENSE)** 开源协议发布。

## 免责声明

本软件仅供学习与研究交流使用，请合理设置并发与重试间隔，遵守学校选课系统使用规范及网络管理规定，勿对学校服务器造成恶意压力。
