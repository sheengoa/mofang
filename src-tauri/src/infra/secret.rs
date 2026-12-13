//! 机密封存（2026-12-05）：AI 渠道 API Key 这类「落库后不该被直接读出」的
//! 小段机密。封存值是带方案前缀的文本（`sealed:v1:<方案>:<base64>`），直接
//! 存进原有 TEXT 列——表结构不变，备份 / 存储迁移 / 导入都是原样搬运。
//!
//! 两种方案，按平台能力选：
//! - Windows：DPAPI（CurrentUser 作用域）。密钥材料由系统按用户账户保管，
//!   密文只在「同一台机器的同一个 Windows 账户」下解得开。
//! - Linux：本机密钥文件（<应用数据目录>/secrets/secret.key，0600）封存的
//!   age 密文（X-Wing：ML-KEM-768 + X25519 混合，age 0.13 的默认身份类型）。没有接桌面密钥环（Secret Service）——它不是处处都有：
//!   无 D-Bus 会话 / 轻量窗口管理器下调用会失败或挂起，可靠性优先于
//!   「绑定登录会话」。这一方案挡的是「只拿到数据库」的泄露：备份包、云同步
//!   的存储目录、被拷走的库文件；拿到整个账户的攻击者不在防护范围内。
//!
//! 解不开怎么办：数据库换了机器 / 系统账户，或密钥文件丢失，封存值一律
//! 视为「已锁」——调用方提示用户重新输入（open 返回 Err，文案见
//! LOCKED_HINT）。未封存的值（旧库里的明文）原样放行，启动时由
//! db::seal_plaintext_api_keys 幂等补封。
//!
//! 命令路径上不做文件 IO：init 是唯一读写密钥文件的地方，装好的密钥材料
//! 常驻内存，之后的封存 / 解封只查内存（守卫规则 32：同步命令不得做
//! 文件 IO——静态审计沿命令调用图看不到任何文件读写）。

use std::path::Path;
use std::sync::{Arc, OnceLock};

#[cfg(any(not(windows), test))]
use age::secrecy::ExposeSecret as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;

/// 封存值前缀；其后是方案名与 base64 载荷：sealed:v1:age:… / sealed:v1:dpapi:…
const SEALED_PREFIX: &str = "sealed:v1:";

/// 解不开时的统一提示（设置页、测速与生成报错共用同一句话）。
pub(crate) const LOCKED_HINT: &str =
    "API Key 无法在本机解密（密钥是在其他电脑或系统账户下保存的），请到 设置 → 画布 重新输入";

/// 库里一列 Key 的展示状态（设置页用）：明文只在解得开时给出。
pub(crate) struct KeyStatus {
    pub set: bool,
    /// 有值但解不开：需要用户重新输入。
    pub locked: bool,
    /// 解开的明文（未封存的旧值即其本身）。
    pub plaintext: Option<String>,
}

pub(crate) fn is_sealed(stored: &str) -> bool {
    stored.starts_with(SEALED_PREFIX)
}

/// 封存明文（空串原样返回，调用方据此跳过）。Err = 本机密钥存储不可用。
pub(crate) fn seal(plaintext: &str) -> Result<String, String> {
    if plaintext.is_empty() {
        return Ok(String::new());
    }
    global().seal(plaintext.as_bytes())
}

/// 解开封存值。未封存的值原样放行（旧库明文）。Err = 已锁 / 损坏，
/// 原因只供日志，对用户统一说 LOCKED_HINT。
pub(crate) fn open(stored: &str) -> Result<String, String> {
    if !is_sealed(stored) {
        return Ok(stored.to_string());
    }
    global().open(stored).and_then(|bytes| {
        String::from_utf8(bytes).map_err(|_| "封存内容不是合法 UTF-8".to_string())
    })
}

pub(crate) fn key_status(stored: &str) -> KeyStatus {
    if stored.trim().is_empty() {
        return KeyStatus {
            set: false,
            locked: false,
            plaintext: None,
        };
    }
    match open(stored) {
        Ok(plain) => KeyStatus {
            set: true,
            locked: false,
            plaintext: Some(plain),
        },
        Err(_) => KeyStatus {
            set: true,
            locked: true,
            plaintext: None,
        },
    }
}

/// 启动时定位并装载本机密钥存储（必须在任何封存 / 解封之前调用一次，
/// lib.rs setup 里先于 init_db）。这是全模块唯一读写密钥文件的地方：
/// 装载后密钥材料常驻内存，命令路径上的 seal / open 只查内存不做文件 IO
/// （守卫规则 32：同步命令不得做文件 IO）。key_dir = 应用数据目录。
/// 密钥文件不可用不阻断启动：此后 seal 报错、open 视为已锁，渠道功能
/// 退化为「请重新输入」，下次启动再试。
pub(crate) fn init(key_dir: &Path) {
    let store = Store::load_platform(key_dir);
    if let Err(reason) = &store.primary {
        log::error!("[secret] 本机密钥存储不可用：{reason}；API Key 将无法封存与解封");
    }
    let _ = STORE.set(store);
}

static STORE: OnceLock<Store> = OnceLock::new();

/// 进程级存储。没走过 init（只可能是测试）时用进程内随机密钥：不读盘、
/// 不写盘——生产路径 init 先于一切封存，这里的兜底永远不会落到用户数据上。
fn global() -> &'static Store {
    static EPHEMERAL: OnceLock<Store> = OnceLock::new();
    STORE.get().unwrap_or_else(|| {
        log::warn!("[secret] 密钥存储未初始化，使用进程内临时密钥（仅测试环境应出现）");
        EPHEMERAL.get_or_init(Store::ephemeral)
    })
}

// ── 存储 ────────────────────────────────────────────────────

/// 本机密钥材料 + 封存 / 解封。方案分发在 open：按封存值自带的方案名走，
/// 不认得的方案（别的平台封的）就是「已锁」。
struct Store {
    primary: Result<Primary, String>,
}

enum Primary {
    #[cfg(windows)]
    WindowsDpapi,
    Age(Arc<age::pq::Identity>),
}

impl Store {
    /// 按平台能力装载（Windows DPAPI 无密钥材料；其余平台读 / 建密钥文件）。
    #[cfg(windows)]
    fn load_platform(_key_dir: &Path) -> Store {
        Store {
            primary: Ok(Primary::WindowsDpapi),
        }
    }

    #[cfg(not(windows))]
    fn load_platform(key_dir: &Path) -> Store {
        let secrets = key_dir.join("secrets");
        Store {
            primary: load_or_create_age_key(&secrets).map(Primary::Age),
        }
    }

    /// 未初始化兜底：密钥只在内存里。
    fn ephemeral() -> Store {
        Store {
            primary: Ok(Primary::Age(Arc::new(age::pq::Identity::generate()))),
        }
    }

    /// 显式密钥目录的 age 方案（全平台可测：Windows 上也走这条验证 age
    /// 分支）。仅供测试构造——生产端 Windows 走 DPAPI、Linux 走默认密钥目录。
    #[cfg(test)]
    fn with_age_key_dir(key_dir: &Path) -> Store {
        Store {
            primary: load_or_create_age_key(key_dir).map(Primary::Age),
        }
    }

    fn seal(&self, plaintext: &[u8]) -> Result<String, String> {
        match self.primary.as_ref().map_err(|reason| reason.clone())? {
            #[cfg(windows)]
            Primary::WindowsDpapi => seal_dpapi(plaintext),
            Primary::Age(identity) => seal_age(identity, plaintext),
        }
    }

    fn open(&self, stored: &str) -> Result<Vec<u8>, String> {
        let (scheme, payload) = split_sealed(stored)?;
        match (scheme, self.primary.as_ref()) {
            ("age", Ok(Primary::Age(identity))) => open_age(identity, payload),
            #[cfg(windows)]
            ("dpapi", Ok(Primary::WindowsDpapi)) => open_dpapi(payload),
            ("age", Err(reason)) => Err(format!("本机密钥文件不可用：{reason}")),
            (scheme, primary) => Err(format!(
                "此密文由 {scheme} 方案封存，本机{}没有对应密钥",
                if primary.is_err() { "密钥存储" } else { "" }
            )),
        }
    }
}

fn split_sealed(stored: &str) -> Result<(&str, &str), String> {
    let rest = stored.strip_prefix(SEALED_PREFIX).ok_or("不是封存值")?;
    let (scheme, payload) = rest.split_once(':').ok_or("封存值缺少方案名")?;
    if scheme.is_empty() || payload.is_empty() {
        return Err("封存值为空".to_string());
    }
    Ok((scheme, payload))
}

fn seal_value(scheme: &str, bytes: &[u8]) -> String {
    format!("{SEALED_PREFIX}{scheme}:{}", BASE64_STANDARD.encode(bytes))
}

// ── 方案：age（密钥文件）── Linux 的主方案（Windows 生产走 DPAPI）；
// 密钥文件管理簇在 Windows 仅测试编译（any(not(windows), test)）。

#[cfg(any(not(windows), test))]
fn load_or_create_age_key(key_dir: &Path) -> Result<Arc<age::pq::Identity>, String> {
    let path = key_dir.join("secret.key");
    std::fs::create_dir_all(key_dir).map_err(|e| format!("密钥目录创建失败：{e}"))?;
    restrict_key_dir(key_dir);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // 首次：生成新密钥并独占创建。并发首启只有一方创建成功，另
            // 一方读到胜出者写下的文件——两边的密钥一致。
            let identity = age::pq::Identity::generate();
            return match create_key_file(&path, identity.to_string().expose_secret().as_bytes()) {
                Ok(()) => Ok(Arc::new(identity)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    let winner = std::fs::read_to_string(&path)
                        .map_err(|e| format!("密钥文件读取失败：{e}"))?;
                    parse_age_identity(&winner).map(Arc::new)
                }
                Err(error) => Err(format!("密钥文件创建失败：{error}")),
            };
        }
        Err(error) => return Err(format!("密钥文件读取失败：{error}")),
    };
    parse_age_identity(&text).map(Arc::new)
}

#[cfg(any(not(windows), test))]
fn parse_age_identity(text: &str) -> Result<age::pq::Identity, String> {
    use std::str::FromStr as _;
    age::pq::Identity::from_str(text.trim())
        .map_err(|_| "密钥文件内容不是合法的 age 密钥（AGE-SECRET-KEY-PQ-…）".to_string())
}

/// 新建密钥文件；Unix 下创建即 0600（不经 umask 放宽，密钥落盘的瞬间起仅本人可读）。
#[cfg(any(not(windows), test))]
fn create_key_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    write_key_file(options.open(path)?, bytes)
}

/// 密钥目录只允许本人进入（已存在且权限更宽的目录一并收紧）。
#[cfg(unix)]
fn restrict_key_dir(key_dir: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    let _ = std::fs::set_permissions(key_dir, std::fs::Permissions::from_mode(0o700));
}

/// 非 Unix 平台的空实现：Windows 生产不走密钥文件；测试构建（Windows
/// 验证 age 分支）与其它平台保编译完整。
#[cfg(all(not(unix), any(not(windows), test)))]
fn restrict_key_dir(_key_dir: &Path) {}

#[cfg(any(not(windows), test))]
fn write_key_file(mut file: std::fs::File, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    file.write_all(bytes)?;
    // 落盘即持久：密钥文件写了一半就断电，等于全部已封存的 Key 作废。
    file.sync_all()
}

fn seal_age(identity: &age::pq::Identity, plaintext: &[u8]) -> Result<String, String> {
    let ciphertext =
        age::encrypt(&identity.to_public(), plaintext).map_err(|e| format!("age 封存失败：{e}"))?;
    Ok(seal_value("age", &ciphertext))
}

fn open_age(identity: &age::pq::Identity, payload: &str) -> Result<Vec<u8>, String> {
    let ciphertext = BASE64_STANDARD
        .decode(payload)
        .map_err(|_| "封存载荷不是合法 base64".to_string())?;
    age::decrypt(identity, &ciphertext).map_err(|_| "age 解封失败：不是本机密钥封存的".to_string())
}

// ── 方案：Windows DPAPI ─────────────────────────────────────

/// DPAPI 附加熵：把密文绑定到本用途，原样拷走的 blob 换个调用方也解不开。
#[cfg(windows)]
const DPAPI_ENTROPY: &[u8] = b"ai.sheengo.mofang/sealed/v1";

#[cfg(windows)]
fn dpapi_transform(protect: bool, input: &[u8], entropy: Option<&[u8]>) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    // blob 里的指针必须在 API 调用期间有效。
    let input_blob = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_ptr() as *mut u8,
    };
    let entropy_storage = entropy.map(|bytes| CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr() as *mut u8,
    });
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let what = if protect { "加密" } else { "解密" };
    let bytes;
    unsafe {
        let result = if protect {
            CryptProtectData(
                &input_blob,
                windows::core::PCWSTR::null(),
                entropy_storage
                    .as_ref()
                    .map(|blob| blob as *const CRYPT_INTEGER_BLOB),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input_blob,
                None,
                entropy_storage
                    .as_ref()
                    .map(|blob| blob as *const CRYPT_INTEGER_BLOB),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        result.map_err(|error| format!("DPAPI {what}失败：{error}"))?;
        bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        // 明文不留在系统分配的缓冲区里。
        for index in 0..output.cbData as usize {
            (output.pbData.add(index) as *mut u8).write_volatile(0);
        }
        let _ = LocalFree(HLOCAL(output.pbData as *mut _));
    }
    Ok(bytes)
}

#[cfg(windows)]
fn seal_dpapi(plaintext: &[u8]) -> Result<String, String> {
    dpapi_transform(true, plaintext, Some(DPAPI_ENTROPY)).map(|blob| seal_value("dpapi", &blob))
}

#[cfg(windows)]
fn open_dpapi(payload: &str) -> Result<Vec<u8>, String> {
    let blob = BASE64_STANDARD
        .decode(payload)
        .map_err(|_| "封存载荷不是合法 base64".to_string())?;
    dpapi_transform(false, &blob, Some(DPAPI_ENTROPY))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mofang-secret-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const SAMPLE: &str = "sk-proj-ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

    #[test]
    fn sealed_value_roundtrips_and_hides_the_plaintext() {
        let store = Store::with_age_key_dir(&scratch_dir());
        let sealed = store.seal(SAMPLE.as_bytes()).unwrap();
        assert!(
            sealed.starts_with("sealed:v1:age:"),
            "封存值应带方案前缀：{sealed}"
        );
        assert!(!sealed.contains(SAMPLE), "封存值不得含明文");
        assert!(!sealed.contains("sk-proj"), "封存值不得泄露明文片段");
        // 同一密钥可重复解封；每次封存的密文都不同（随机 nonce）。
        assert_eq!(store.open(&sealed).unwrap(), SAMPLE.as_bytes());
        assert_ne!(store.seal(SAMPLE.as_bytes()).unwrap(), sealed);
    }

    #[test]
    fn a_different_key_cannot_open_sealed_values() {
        let here = Store::with_age_key_dir(&scratch_dir());
        let elsewhere = Store::with_age_key_dir(&scratch_dir());
        let sealed = here.seal(SAMPLE.as_bytes()).unwrap();
        assert!(elsewhere.open(&sealed).is_err(), "换一把密钥必须解不开");
        assert_eq!(here.open(&sealed).unwrap(), SAMPLE.as_bytes());
    }

    #[test]
    fn tampered_payload_is_rejected() {
        let store = Store::with_age_key_dir(&scratch_dir());
        let sealed = store.seal(SAMPLE.as_bytes()).unwrap();
        // 翻转载荷最后一个 base64 字符：认证加密必须拒绝被改过的密文。
        let last = sealed.len() - 1;
        let mut tampered = sealed.clone();
        tampered.replace_range(last.., if &sealed[last..] == "A" { "B" } else { "A" });
        assert!(store.open(&tampered).is_err(), "被篡改的封存值必须解不开");
    }

    #[test]
    fn legacy_plaintext_passes_through_and_broken_values_are_locked() {
        // 旧库明文：原样放行，不报错（启动迁移会补封）。
        assert!(!is_sealed("sk-legacy"));
        assert_eq!(open("sk-legacy").unwrap(), "sk-legacy");
        assert_eq!(open("").unwrap(), "");
        // 未知方案 / 缺载荷 / 坏 base64：一律「已锁」，不 panic。
        let store = Store::with_age_key_dir(&scratch_dir());
        for broken in [
            "sealed:v1:quantum:AAAA",
            "sealed:v1:age:",
            "sealed:v1:",
            "sealed:v1:age",
            "sealed:v1:age:not-base64!!",
        ] {
            assert!(store.open(broken).is_err(), "{broken} 应视为已锁");
        }
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_roundtrips_under_the_current_user() {
        let store = Store::load_platform(&scratch_dir());
        let sealed = store.seal(SAMPLE.as_bytes()).unwrap();
        assert!(
            sealed.starts_with("sealed:v1:dpapi:"),
            "Windows 应走 DPAPI：{sealed}"
        );
        assert!(!sealed.contains("sk-proj"));
        assert_eq!(store.open(&sealed).unwrap(), SAMPLE.as_bytes());
        // 篡改载荷：认证失败，视为已锁。
        let mut tampered = sealed.clone();
        tampered.replace_range(
            tampered.len() - 1..,
            if sealed.ends_with('A') { "B" } else { "A" },
        );
        assert!(store.open(&tampered).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_blob_is_bound_to_our_entropy() {
        // 同一账户、不带本用途附加熵封出的 blob，本模块解不开（用途绑定）。
        let foreign = dpapi_transform(true, SAMPLE.as_bytes(), None).unwrap();
        let store = Store::load_platform(&scratch_dir());
        assert!(store.open(&seal_value("dpapi", &foreign)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn key_file_is_owner_only_and_survives_reload() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = scratch_dir().join("secrets");
        let store = Store::with_age_key_dir(&dir);
        let sealed = store.seal(SAMPLE.as_bytes()).unwrap();
        let key_mode = std::fs::metadata(dir.join("secret.key"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(key_mode, 0o600, "密钥文件应仅本人可读写");
        let dir_mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700, "密钥目录应仅本人可进入");
        // 重启后同一目录重新装载：还能解开封存值（密钥持久）。
        let reloaded = Store::with_age_key_dir(&dir);
        assert_eq!(reloaded.open(&sealed).unwrap(), SAMPLE.as_bytes());
    }

    #[test]
    fn key_status_tells_set_and_locked_apart() {
        let empty = key_status("  ");
        assert!(!empty.set && !empty.locked && empty.plaintext.is_none());
        let legacy = key_status("sk-legacy");
        assert!(legacy.set && !legacy.locked);
        assert_eq!(legacy.plaintext.as_deref(), Some("sk-legacy"));
        // 别的密钥封的值：有值、已锁、不给明文。全局存储在 Windows 上是
        // DPAPI、其余平台是另一把临时密钥——两种平台下这条都解不开。
        let elsewhere = Store::with_age_key_dir(&scratch_dir());
        let foreign = elsewhere.seal(SAMPLE.as_bytes()).unwrap();
        let locked = key_status(&foreign);
        assert!(
            locked.set && locked.locked,
            "没有对应密钥的封存值应报告为已锁"
        );
        assert!(locked.plaintext.is_none());
    }
}
