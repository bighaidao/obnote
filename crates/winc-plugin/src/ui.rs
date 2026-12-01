//! 声明式插件 UI 中间表示（IR）。
//!
//! 本模块不依赖任何图形库，通过 [`UiTree`] 描述界面结构、[`UiNodeId`] 保持跨帧交互状态稳定，
//! 并通过 [`UiAction`] 与 [`UiEffect`] 完成用户交互闭环。

/// 稳定的 UI 节点标识符，由逻辑键名经 FNV-1a 64 位哈希确定性生成。
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug, Ord, PartialOrd)]
pub struct UiNodeId(pub u64);

impl UiNodeId {
    /// 使用确定性 FNV-1a 64 位哈希算法从逻辑键名生成 [`UiNodeId`]。
    #[must_use]
    pub fn from_key(key: &str) -> Self {
        const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
        const PRIME: u64 = 0x0100_0000_01b3;

        let mut hash = OFFSET_BASIS;
        for &byte in key.as_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(PRIME);
        }
        Self(hash)
    }
}

/// 语义化视觉色调令牌，由宿主映射到当前主题调色板。
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug, Default)]
pub enum Tone {
    /// 默认前景色与标准背景。
    #[default]
    Default,
    /// 弱化/次要文本或元素。
    Muted,
    /// 主题强调色。
    Accent,
    /// 主题强调色填充（用于高亮按钮或今日标记）。
    AccentFill,
    /// 成功状态色。
    Success,
    /// 警告状态色。
    Warning,
    /// 危险/报错状态色。
    Danger,
}

/// 水平或垂直布局中的交叉轴对齐方式。
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug, Default)]
pub enum Align {
    /// 起始端对齐。
    #[default]
    Start,
    /// 居中对齐。
    Center,
    /// 末尾端对齐。
    End,
}

/// 声明式 UI 节点树元素。
#[derive(Clone, Debug, PartialEq)]
pub enum UiNode {
    /// 垂直堆叠容器。
    VStack {
        /// 节点稳定标识。
        id: UiNodeId,
        /// 子节点间距（像素）。
        gap: f32,
        /// 容器内边距（像素）。
        padding: f32,
        /// 子节点列表。
        children: Vec<UiNode>,
    },
    /// 水平堆叠容器。
    HStack {
        /// 节点稳定标识。
        id: UiNodeId,
        /// 子节点间距（像素）。
        gap: f32,
        /// 交叉轴对齐方式。
        align: Align,
        /// 子节点列表。
        children: Vec<UiNode>,
    },
    /// 只读文本标签。
    Label {
        /// 节点稳定标识。
        id: UiNodeId,
        /// 展示文本内容。
        text: String,
        /// 语义色调。
        tone: Tone,
        /// 是否加粗显示。
        bold: bool,
        /// 是否使用小号字体。
        small: bool,
    },
    /// 可点击按钮。
    Button {
        /// 节点稳定标识。
        id: UiNodeId,
        /// 按钮文本。
        label: String,
        /// 语义色调。
        tone: Tone,
        /// 是否处于激活/选中态。
        active: bool,
        /// 点击时回传给插件的动作载荷。
        action_payload: String,
    },
    /// 水平分割线。
    Divider,
    /// 弹性空白占位符，用于撑开布局空间。
    Spacer,
    /// 可滚动列表容器。
    ScrollList {
        /// 节点稳定标识（宿主据此保留滚动偏移量）。
        id: UiNodeId,
        /// 列表项节点集合。
        items: Vec<UiNode>,
    },
    /// 等宽网格容器（适用于日历 7/8 列视图或卡片网格）。
    Grid {
        /// 节点稳定标识。
        id: UiNodeId,
        /// 网格列数。
        columns: usize,
        /// 单元格间距（像素）。
        gap: f32,
        /// 网格单元格集合。
        cells: Vec<GridCell>,
    },
}

/// [`UiNode::Grid`] 中的单个网格单元。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridCell {
    /// 单元格稳定标识。
    pub id: UiNodeId,
    /// 主标签文字。
    pub label: String,
    /// 可选副标签文字。
    pub sub_label: Option<String>,
    /// 单元格语义色调。
    pub tone: Tone,
    /// 是否高亮显示（例如当前日期）。
    pub highlight: bool,
    /// 指示点数量（例如日记存在标记）。
    pub dot_count: u8,
    /// 是否置灰显示（例如非本月日期）。
    pub muted: bool,
    /// 可选点击动作载荷；为 `None` 时单元格不可点击。
    pub action_payload: Option<String>,
}

/// 插件视图的完整声明式 UI 树。
#[derive(Clone, Debug, PartialEq)]
pub struct UiTree {
    /// 根节点。
    pub root: UiNode,
}

impl UiTree {
    /// 使用给定根节点构造 [`UiTree`]。
    #[must_use]
    pub const fn new(root: UiNode) -> Self {
        Self { root }
    }
}

/// 宿主回传给插件的用户交互事件。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiAction {
    /// 用户点击了可交互节点。
    Click {
        /// 被点击节点的 [`UiNodeId`]。
        node_id: UiNodeId,
        /// 节点携带的动作载荷。
        payload: String,
    },
}

/// 插件处理命令、任务或 UI 交互后对视图缓存的影响。
#[derive(Copy, Clone, Eq, PartialEq, Debug, Default)]
pub enum UiEffect {
    /// 视图数据已变更，宿主需将对应视图标记为脏并重新渲染。
    Changed,
    /// 视图数据未变更，宿主可继续复用缓存布局。
    #[default]
    Unchanged,
}
