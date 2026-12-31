/// Kiểu dữ liệu của một khoá thiết lập.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingKind {
    /// Đúng/sai.
    Bool,
    /// Số nguyên không dấu 32 bit.
    U32,
    /// Số nguyên không dấu 64 bit (bị chặn ở `i64::MAX` để ghi được TOML).
    U64,
    /// Số thực.
    F64,
    /// Chuỗi.
    Str,
    /// Chuỗi tuỳ chọn — nhập rỗng nghĩa là xoá (bỏ ghi đè).
    OptStr,
    /// Danh sách chuỗi: JSON `["a","b"]` hoặc phân tách phẩy `a, b`.
    StrList,
    /// Danh sách số nguyên: JSON hoặc phân tách phẩy.
    I64List,
}

impl SettingKind {
    /// Nhãn hiển thị cho CLI/UI.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Bool => "đúng/sai",
            Self::U32 | Self::U64 => "số nguyên",
            Self::F64 => "số thực",
            Self::Str => "chuỗi",
            Self::OptStr => "chuỗi (bỏ trống = xoá)",
            Self::StrList => "danh sách chuỗi",
            Self::I64List => "danh sách số",
        }
    }
}

/// Tầng khoá cấu hình theo D19.4 — web session bị chiếm không được trở thành đường
/// sửa các khoá bảo mật.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingTier {
    /// Sửa được từ UI và CLI.
    A,
    /// UI chỉ xem; sửa chỉ qua CLI tương tác, cần TTY và xác nhận `y/N`.
    B,
}

impl SettingTier {
    /// Nhãn đầy đủ.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::A => "A (UI + CLI)",
            Self::B => "B (chỉ CLI)",
        }
    }

    /// Ký hiệu ngắn cho bảng `config list`.
    #[must_use]
    pub fn short(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
        }
    }

    /// Tầng B bắt buộc CLI tương tác — UI không được phép sửa (chỉ xem + gợi ý lệnh).
    #[must_use]
    pub fn cli_only(self) -> bool {
        matches!(self, Self::B)
    }
}

/// Khoá có hiệu lực ngay ở tiến trình sau hay phải restart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingApply {
    /// Áp dụng cho run/tiến trình kế tiếp.
    Hot,
    /// Ghi được nhưng phải `beanctl restart` mới có hiệu lực.
    Restart,
}

impl SettingApply {
    /// Nhãn hiển thị.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Hot => "hot",
            Self::Restart => "restart",
        }
    }
}

/// Nơi lưu của một khoá (M29 mục 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingStore {
    /// `bean.toml` — cấu hình tĩnh, không bao giờ chứa key.
    BeanToml,
    /// `data.dir/settings-state.json` — lựa chọn runtime (llm profile/model + voice).
    SettingsState,
}

impl SettingStore {
    /// Nhãn hiển thị.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::BeanToml => "bean.toml",
            Self::SettingsState => "settings-state.json",
        }
    }
}

/// Nguồn của giá trị đang hiển thị — cách giải bẫy "file thắng toml" (AGENTS 22.24).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingSource {
    /// Giá trị serde mặc định (khoá không có trong file).
    Default,
    /// Trong `bean.toml` (seed, chưa bị state ghi đè).
    BeanToml,
    /// Trong `data.dir/settings-state.json`.
    SettingsState,
}

impl SettingSource {
    /// Nhãn tiếng Việt hiển thị CLI/UI.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "mặc định",
            Self::BeanToml => "bean.toml",
            Self::SettingsState => "settings-state.json",
        }
    }
}

/// Giá trị đã parse của một khoá — kiểu khớp [`SettingKind`] của khoá.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingValue {
    Bool(bool),
    U32(u32),
    U64(u64),
    F64(f64),
    Str(String),
    OptStr(Option<String>),
    StrList(Vec<String>),
    I64List(Vec<i64>),
}

impl SettingValue {
    /// Chuỗi hiển thị cho CLI/UI. Bảng thiết lập không chứa secret nên việc hiển thị
    /// giá trị là an toàn.
    #[must_use]
    pub fn display(&self) -> String {
        match self {
            Self::Bool(value) => value.to_string(),
            Self::U32(value) => value.to_string(),
            Self::U64(value) => value.to_string(),
            Self::F64(value) => value.to_string(),
            Self::Str(value) | Self::OptStr(Some(value)) => value.clone(),
            Self::OptStr(None) => String::new(),
            Self::StrList(items) => format!("[{}]", items.join(", ")),
            Self::I64List(items) => {
                let rendered: Vec<String> = items.iter().map(i64::to_string).collect();
                format!("[{}]", rendered.join(", "))
            }
        }
    }
}

/// Một dòng của bảng thiết lập — mô tả đầy đủ một khoá cấu hình (M29 mục 4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingEntry {
    /// Đường dẫn khoá, ví dụ `llm.model` hoặc `security.sandbox.image`.
    pub path: &'static str,
    /// Kiểu giá trị.
    pub kind: SettingKind,
    /// Tầng A/B theo D19.4.
    pub tier: SettingTier,
    /// `hot` hoặc `restart`.
    pub apply: SettingApply,
    /// Nơi lưu.
    pub store: SettingStore,
    /// Mô tả tiếng Việt (ngôn ngữ mặc định của UI).
    pub desc_vi: &'static str,
    /// Mô tả tiếng Anh.
    pub desc_en: &'static str,
}

/// Kết quả đọc một khoá: giá trị hiệu lực + nguồn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingRead {
    /// Giá trị hiện có hiệu lực (đã gộp state runtime vào seed).
    pub value: String,
    /// Nguồn của giá trị.
    pub source: SettingSource,
}

/// Kết quả một lần ghi (set/unset).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetOutcome {
    /// Nguồn trước khi ghi.
    pub old_source: SettingSource,
    /// Nguồn sau khi ghi.
    pub new_source: SettingSource,
    /// Khoá có cần restart không.
    pub apply: SettingApply,
}
