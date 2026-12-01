//! 插件事件掩码、工作区事件与宿主命令。
//!
//! 通过 [`EventMask`] 位掩码实现热路径 1 周期位测试，避免无订阅插件的分配与分发开销。

use std::ops::{BitAnd, BitOr, BitOrAssign};

use crate::plugin::PluginViewId;

/// 32 位事件订阅掩码，用于快速判断工作区事件是否需要派发到插件。
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug, Default)]
pub struct EventMask(pub u32);

impl EventMask {
    /// 空掩码（不订阅任何事件）。
    pub const NONE: Self = Self(0);
    /// 知识库文件树或目录内容发生变更。
    pub const VAULT_CHANGES: Self = Self(1 << 0);
    /// 用户打开了文件。
    pub const FILE_OPEN: Self = Self(1 << 1);
    /// 用户保存了文件。
    pub const FILE_SAVE: Self = Self(1 << 2);
    /// 工作区中新建了文件。
    pub const FILE_CREATE: Self = Self(1 << 3);
    /// 工作区中重命名了文件。
    pub const FILE_RENAME: Self = Self(1 << 4);
    /// 编辑器文档内容防抖变更。
    pub const DOC_CHANGED_DEBOUNCED: Self = Self(1 << 5);
    /// 用户切换了工作区根目录。
    pub const WORKSPACE_SWITCH: Self = Self(1 << 6);

    /// 返回底层 `u32` 位表示。
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// 从原始 `u32` 位构造 [`EventMask`]。
    #[must_use]
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    /// 判断 `self` 是否完整包含 `other` 中的所有事件位。
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// 判断 `self` 与 `other` 是否存在任意公共事件位（1 周期位测试）。
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    /// 合并两个事件掩码的并集。
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOr for EventMask {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        self.union(rhs)
    }
}

impl BitOrAssign for EventMask {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for EventMask {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

/// 宿主向插件派发的工作区生命周期事件（全权拥有数据，可跨传输边界）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VaultEvent {
    /// 一批相对路径发生磁盘变更。
    VaultChanges {
        /// 变更文件的相对路径列表。
        rel_paths: Vec<String>,
    },
    /// 打开了指定文件。
    FileOpen {
        /// 目标文件相对路径。
        rel_path: String,
    },
    /// 保存了指定文件。
    FileSave {
        /// 目标文件相对路径。
        rel_path: String,
    },
    /// 新建了指定文件。
    FileCreate {
        /// 目标文件相对路径。
        rel_path: String,
    },
    /// 重命名了指定文件。
    FileRename {
        /// 原相对路径。
        old_rel_path: String,
        /// 新相对路径。
        new_rel_path: String,
    },
    /// 当前编辑文档发生防抖变更。
    DocChangedDebounced {
        /// 文档相对路径。
        rel_path: String,
    },
    /// 切换到了新的工作区。
    WorkspaceSwitch {
        /// 新工作区名称。
        root_name: String,
    },
}

impl VaultEvent {
    /// 返回当前事件对应的 [`EventMask`] 单比特标志。
    #[must_use]
    pub const fn event_mask(&self) -> EventMask {
        match self {
            Self::VaultChanges { .. } => EventMask::VAULT_CHANGES,
            Self::FileOpen { .. } => EventMask::FILE_OPEN,
            Self::FileSave { .. } => EventMask::FILE_SAVE,
            Self::FileCreate { .. } => EventMask::FILE_CREATE,
            Self::FileRename { .. } => EventMask::FILE_RENAME,
            Self::DocChangedDebounced { .. } => EventMask::DOC_CHANGED_DEBOUNCED,
            Self::WorkspaceSwitch { .. } => EventMask::WORKSPACE_SWITCH,
        }
    }
}

/// 宿主通知级别。
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum NotifyLevel {
    /// 普通提示。
    Info,
    /// 警告提示。
    Warning,
    /// 错误提示。
    Error,
}

/// 面向编辑器缓冲区的纯文本增量编辑操作。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    /// 起始字节偏移。
    pub start_byte: usize,
    /// 结束字节偏移。
    pub end_byte: usize,
    /// 替换后的新文本。
    pub new_text: String,
}

/// 插件向宿主发出的异步/延迟执行指令（不直接借用编辑器或帧状态）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostCommand {
    /// 打开指定相对路径文件，可选是否进入预览模式。
    OpenFile {
        /// 目标文件相对路径。
        rel_path: String,
        /// 是否以预览方式打开。
        preview: bool,
    },
    /// 若目标文件不存在则创建并写入初始内容。
    CreateFileIfAbsent {
        /// 目标文件相对路径。
        rel_path: String,
        /// 初始文件内容。
        content: String,
    },
    /// 向用户展示一条状态提示通知。
    Notify {
        /// 通知级别。
        level: NotifyLevel,
        /// 提示文本。
        message: String,
    },
    /// 标记指定插件视图为脏，请求宿主重新渲染。
    InvalidateView(PluginViewId),
    /// 提交后台异步任务。
    SpawnJob {
        /// 任务去重/识别键。
        job_key: String,
        /// 任务输入载荷。
        payload: String,
    },
    /// 对当前活动文档应用一组文本编辑。
    ApplyTextEdits {
        /// 有序编辑操作列表。
        edits: Vec<TextEdit>,
    },
}
