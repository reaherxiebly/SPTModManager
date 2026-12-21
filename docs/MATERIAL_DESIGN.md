# Material Design 3 Expressive (M3E) 设计规范与组件库重构说明

> **已停用**：本文记录 v2.14.0 – v2.20.0 使用的 Material 3 界面与 `@m3e/web` 组件库。v2.21.0 起界面全部重写，不再使用该组件库，现行结构见 [DEVELOPMENT.md](DEVELOPMENT.md)「技术架构」与「设计要点」。

## 1. 最新 Material Design 规范调研（2025–2026）

Google 最新一代 Material Design 规范为 **Material Design 3 Expressive (M3E)**（基于 M3 演进，采用 2025 动态色彩引擎 `specVersion: "2025"`），核心规则包括：

1. **动态色彩与表面色调层级（Dynamic Color & Tonal Surfaces）**
   - 基于 HCT 感知色彩空间（`@material/material-color-utilities`），由单个种子色（Seed Color）自动推导 50+ 无障碍对比度安全的语义色彩角色（`primary` / `secondary` / `tertiary` / `error` 及其 `on-*`、`-container`、`-fixed` 角色）。
   - 使用 5 级表面容器（`surface-container-lowest` → `low` → `default` → `high` → `highest`）区分结构层级，减少冗余的硬边框与重阴影噪音。
2. **弹簧物理动效（Expressive Spring Motion）**
   - 以空间弹簧（Spatial Springs，用于位移动画、形变与展开，带自然轻回弹）和效果弹簧（Effects Springs，用于颜色/透明度/状态层，无回弹）替代传统线性缓动，通过 CSS `linear(...)` 采样实现并遵循 `prefers-reduced-motion`。
3. **扩展形状尺度与按压形变（Shape Scale & Morphing）**
   - 形状刻度覆盖 `none (0px)`、`extra-small (4px)`、`small (8px)`、`medium (12px)`、`large (16px)`、`large-increased (20px)`、`extra-large (28px)`、`full (9999px)`。
   - 交互元素（如按钮、按钮组、导航项、种子色块）在按压或选中时通过弹簧过渡发生圆角形变（例如胶囊 `9999px` ⇄ 圆角矩形 `8px–12px`）。
4. **增强排版与桌面端密度**
   - 15 级基础排版 + 15 级强调（Emphasized）排版，配合 CJK 行高优化与 `tabular-nums` 等宽数字。
   - 桌面应用使用 `--md-sys-density-scale: -1` 兼顾触达面积与信息密度。
5. **核心组件模式更新**
   - **展开式导航轨（Expanded Navigation Rail）** 替代传统桌面抽屉，选中态使用 `secondary-container` 胶囊指示器。
   - **连接按钮组（Connected Button Group）**、5 档按钮尺寸（`extra-small`–`extra-large`）、波浪线性进度条（`variant="wavy"`）与形变加载指示器（`m3e-loading-indicator`）。

## 2. Web 组件库选型对比

| 组件库 | 最新版本 | M3 Expressive 支持 | 技术形态 | 结论 |
|---|---|---|---|---|
| **`@m3e/web`** (`matraic/m3e`) | `2.14.1` | 完整实现 M3E 2025（含 `@material/material-color-utilities@0.4.0`、弹簧动效、波浪进度条、连接按钮组、形变加载器等 147 个自定义元素） | 原生 Web Components（零框架绑定、ESM 按需打包） | **最终选用** |
| `beercss` + `material-dynamic-colors` | `5.0.3` / `1.2.0` | 支持 M3E 样式 | 轻量 CSS 框架 | 全局语义标签选择器侵入强，不适合与现有复杂布局混用 |
| `mdui` | `2.1.5` | 标准 M3（`mcu@0.3.0`） | Web Components | 偏标准 M3，缺少 M3E 2025 弹簧动效与波浪/形变组件 |
| `@material/web` | `2.5.0` | 仅基础 M3 | Google 官方 Web Components | 已进入维护模式（pending new maintainers），缺少 Card/NavRail/Snackbar/Tooltip |

## 3. 本地安装与离线打包

组件库已通过 npm 安装至本地 `node_modules/@m3e/web`（及打包工具 `esbuild`），并通过 `scripts/build-m3e.js` 离线构建至 `public/vendor/m3e/`，确保 Tauri 桌面版完全离线运行、零外部 CDN 依赖：

```powershell
npm run build:ui
```

产物：
- `public/vendor/m3e/m3e.js`（约 544 KB 压缩 ESM）：按需打包 13 个 `@m3e/web` 模块（`core`、`theme`、`button`、`icon-button`、`button-group`、`card`、`divider`、`progress-indicator`、`loading-indicator`、`chips`、`callout`、`badge`、`switch`）。
- `public/vendor/m3e/fallback-tokens.css`（约 5.5 KB）：由 `@material/material-color-utilities` 2025 引擎在构建时生成的 `@layer m3e-fallback` 兜底令牌表，保证首帧零闪烁，并在 `<m3e-theme>` 挂载后由无层级 `document.adoptedStyleSheets` 实时接管。

## 4. 本项目 M3E 主题与组件架构

- **根主题容器**：`<m3e-theme id="m3eTheme" color="#3B6858" variant="tonal-spot" scheme="auto" motion="expressive" density="-1" strong-focus>`
- **内置 5 套 Material You 动态配色**（在「设置 → 外观」中切换并持久化到 `localStorage`）：
  - **战术松绿（默认）**：`#3B6858`（`tonal-spot`）
  - **钴蓝工坊**：`#355CA8`（`tonal-spot`）
  - **沙丘琥珀**：`#8E5D28`（`tonal-spot`）
  - **紫韵表达**：`#6750A4`（`tonal-spot`）
  - **极简石墨**：`#5E6368`（`monochrome`）
- **支持切换**：外观模式（跟随系统 / 浅色 / 深色）、动态种子色、动效物理（弹性 / 标准）、对比度（`standard` / `medium` / `high`），统一放在「设置」页最后的「外观」卡片里；侧栏底部的外观按钮只显示当前主题、点击跳到该卡片（不再有第二套主题菜单）。侧边展开导航轨 ⇄ 顶部应用栏用左上角按钮或 `Ctrl+B` 切换（View Transitions）。
- **页面级 M3E 布局对齐**：
  - `概览 / 启动`：4 步独立色调子卡片（含运行态状态灯与全宽连接按钮组）、圆角路径槽与双端统计入口卡。
  - 模组管理使用四个带选中指示器的目录标签、M3 Filter Chips 和行尾操作按钮。状态灯配合文字区分开启、关闭和未安装。
  - `在线模组库`：Fika 筛选芯片、快捷搜索芯片与右下角波浪进度条下载浮窗。
  - `模组安装`：横向紧凑拖放条与链接直装区、路径胶囊与批量操作条。
  - `安装记录`：客户端关键词搜索与按端筛选芯片、端徽章与可拖拽把手日志抽屉。

## 4.1 表单控件规范（2.14 规范化修订）

原生 `<input>` / `<select>` 保留（脚本与 `scripts\*.js` 自动化测试依赖 `checked` / `indeterminate` / `value` / `change`），外观在 `public/styles.css`「M3 表单控件」一节按 M3 组件规范绘制，尺寸取自 `@m3e/web` 组件令牌：

| 控件 | 规范 | 用法 |
|---|---|---|
| 复选框 | 18px、2px 圆角、2px 描边；选中 = primary 填充 + on-primary 对勾；半选 = 横杠；40px 圆形状态层 | 列表多选、安装目标；带文字时用 `label.chk` |
| 单选框 | 20px 圆环 + 10px 圆点 | `label.choice` 选项卡片 |
| 文本框 | Outlined：40px、4px 圆角、`outline` 描边、聚焦 2px primary | 路径、代理等表单字段 |
| 搜索栏 | 全圆角、`surface-container-high`、前置搜索图标 | `<div class="search-bar"><svg/><input aria-label="…"/></div>`，由 `shell.js` 添加清空按钮 |
| 下拉框 | 表单里同文本框 + 尾部实心三角；`.toolbar` / `.page-toolbar` / `.launch-opts` 里为 32px、8px 圆角的「下拉芯片」 | 筛选、排序 |
| 筛选芯片 | 32px、8px 圆角；选中 = `secondary-container` + 前置对勾（与 `m3e-assist-chip` 外形一致） | `.filter-chips .fchip`、`.fika-pill`（内部复选框透明覆盖，仅保留状态与键盘操作） |
| 原生按钮 | 默认 = Outlined；`.primary` = Filled；`.tonal` = Filled Tonal | 表格内与脚本生成的按钮 |

设置页依次展示目录、创建 Headless 实例、画面、网络和外观。模组安装页与安装 SPT 第三步将「安装到」和安装按钮放在同一条操作栏。模组管理在窄窗口下收紧表格列间距，允许工具栏换行，保留行尾操作。

## 4.2 桌面布局与交互

- **导航**　「设置 → 外观 → 导航位置」、左上角按钮和 `Ctrl+B` 共用同一项布局偏好。侧边模式在窗口宽度 ≤ 1280px 时自动使用 96px 导航轨，保留图标和文字。选中指示器只覆盖图标，文字沿用表面前景色。窗口变宽后自动展开。
- **概览**　一键启动时，启动顺序下方显示当前步骤和不定进度条。两端模组统计使用确定进度条，分子是已启用数量，分母是已安装数量。
- **搜索**　模组安装、模组管理、在线模组库和安装记录支持 `Ctrl+F` 聚焦并选中当前关键词。在输入框按 `Esc` 或点击尾部按钮只清空关键词。在线模组库会按原筛选条件重新请求第一页。无匹配时，「显示全部模组」同时解除版本限制，「重置筛选」恢复当前列表的默认条件。
- **键盘操作**　标签页支持左右方向键、Home 和 End。单选组还支持上下方向键。弹窗用 `m3e-focus-trap` 限制焦点，按 Esc 只取消最上层，关闭后焦点回到触发控件。选择目录时按空格选中，按 Enter 进入。日志面板的分隔条支持上下方向键调整高度，Home 和 End 调到最小和最大高度。
- **动效**　导航和分段按钮用 `m3e-selection-indicator` 显示选中状态。页面与弹窗的位移使用空间弹簧，透明度使用效果弹簧。开启系统「减少动态效果」时跳过布局和主题的视图过渡，并取消自定义过渡延迟。
