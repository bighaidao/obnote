//! 插件配置值与设置表单定义。
//!
//! 提供轻量级的 [`PluginValue`]（替代重量级 JSON 依赖）以及用于自动生成设置页面的 [`SettingSchema`]。

use std::collections::BTreeMap;

/// 轻量级、可跨边界传递的插件配置值。
#[derive(Clone, Debug, PartialEq, Default)]
pub enum PluginValue {
    /// 空值。
    #[default]
    Null,
    /// 布尔值。
    Bool(bool),
    /// 64 位有符号整数。
    Int(i64),
    /// 64 位浮点数。
    Float(f64),
    /// UTF-8 字符串。
    String(String),
    /// 有序数组。
    Array(Vec<PluginValue>),
    /// 按键排序的键值对象。
    Object(BTreeMap<String, PluginValue>),
}

impl PluginValue {
    /// 判断当前值是否为 [`PluginValue::Null`]。
    #[must_use]
    pub const fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// 若为布尔值则返回其 `bool`，否则返回 `None`。
    #[must_use]
    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            _ => None,
        }
    }

    /// 若为整数则返回其 `i64`，否则返回 `None`。
    #[must_use]
    pub const fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            _ => None,
        }
    }

    /// 若为浮点数或整数则返回 `f64`，否则返回 `None`。
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub const fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Float(v) => Some(*v),
            Self::Int(v) => Some(*v as f64),
            _ => None,
        }
    }

    /// 若为字符串则返回 `&str`，否则返回 `None`。
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(v) => Some(v.as_str()),
            _ => None,
        }
    }

    /// 若为数组则返回切片 `&[PluginValue]`，否则返回 `None`。
    #[must_use]
    pub fn as_array(&self) -> Option<&[Self]> {
        match self {
            Self::Array(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    /// 若为对象则返回 `&BTreeMap<String, PluginValue>`，否则返回 `None`。
    #[must_use]
    pub const fn as_object(&self) -> Option<&BTreeMap<String, Self>> {
        match self {
            Self::Object(v) => Some(v),
            _ => None,
        }
    }

    /// 若当前值为对象，按 `key` 查找子字段。
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Self> {
        self.as_object().and_then(|map| map.get(key))
    }
}

impl From<bool> for PluginValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i64> for PluginValue {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<i32> for PluginValue {
    fn from(value: i32) -> Self {
        Self::Int(i64::from(value))
    }
}

impl From<f64> for PluginValue {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

impl From<String> for PluginValue {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl From<&str> for PluginValue {
    fn from(value: &str) -> Self {
        Self::String(value.to_owned())
    }
}

impl From<Vec<Self>> for PluginValue {
    fn from(value: Vec<Self>) -> Self {
        Self::Array(value)
    }
}

impl From<BTreeMap<String, Self>> for PluginValue {
    fn from(value: BTreeMap<String, Self>) -> Self {
        Self::Object(value)
    }
}

/// 插件设置表单描述，供宿主自动渲染设置界面。
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SettingSchema {
    /// 设置项列表，按界面展示顺序排列。
    pub fields: Vec<SettingField>,
}

impl SettingSchema {
    /// 使用给定字段列表构造 [`SettingSchema`]。
    #[must_use]
    pub const fn new(fields: Vec<SettingField>) -> Self {
        Self { fields }
    }

    /// 构造不包含任何字段的空 [`SettingSchema`]。
    #[must_use]
    pub const fn empty() -> Self {
        Self { fields: Vec::new() }
    }
}

/// 单个插件设置项的元数据描述。
#[derive(Clone, Debug, PartialEq)]
pub struct SettingField {
    /// 配置键名，对应 [`PluginValue::Object`] 中的字段名。
    pub key: String,
    /// 面向用户的设置项标题。
    pub label: String,
    /// 可选的补充说明文字。
    pub description: Option<String>,
    /// 控件类型与约束。
    pub kind: SettingKind,
    /// 默认配置值。
    pub default: PluginValue,
}

/// 插件设置项的控件类型与取值约束。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingKind {
    /// 开关型布尔值。
    Bool,
    /// 单行文本输入。
    Text,
    /// 固定选项下拉框。
    Select(Vec<String>),
    /// 带上下界约束的整数输入。
    Int {
        /// 允许的最小值（含）。
        min: i64,
        /// 允许的最大值（含）。
        max: i64,
    },
}
