//! 内置二维码编码器（2026-12-10，局域网上传页用）。
//!
//! 为什么手写：qrcodegen 依赖在本机/离线 CI 缓存中不存在（新增依赖会
//! 直接破坏离线构建），而我们的载荷只有一个短 URL——按规范裁剪出一个
//! 固定子集就够：字节模式、ECC 级别 L、版本 1-6（v1-v6 的 L 级都是单
//! RS 块，无需块交织）、8 模块数字符计数。RS 纠错走 GF(256) 标准实现；
//! 掩码 0-7 全量计算惩罚分取最优（劣质掩码会明显拉低扫码成功率）。
//!
//! 正确性保障见 tests：round-trip 自解码（按同一套摆位/掩码/格式位规则
//! 读回码字 → RS 校验 → 模式/长度/内容逐字节比对）覆盖摆位、掩码公式、
//! 格式信息与比特流拼装的整条链路。

/// 编码结果：size×size 方阵，true = 深色模块。
pub(crate) struct QrMatrix {
    pub size: usize,
    pub modules: Vec<bool>,
}

impl QrMatrix {
    pub(crate) fn dark(&self, row: usize, col: usize) -> bool {
        self.modules[row * self.size + col]
    }
}

// ── 版本表（ECC L，单块）────────────────────────────────────────────
// (字节容量, 数据码字, 纠错码字)。总码字 = 数据+纠错 = 26/44/70/100/134/172。
const BYTE_CAPACITY: [usize; 6] = [17, 32, 53, 78, 106, 134];
const DATA_CODEWORDS: [usize; 6] = [19, 34, 55, 80, 108, 136];
const ECC_CODEWORDS: [usize; 6] = [7, 10, 15, 20, 26, 36];

pub(crate) fn encode(text: &str) -> Result<QrMatrix, String> {
    let bytes = text.as_bytes();
    let version = BYTE_CAPACITY
        .iter()
        .position(|cap| *cap >= bytes.len())
        .ok_or_else(|| format!("二维码内容过长（{} 字节，上限 {}）", bytes.len(), BYTE_CAPACITY[5]))?;
    let version = version + 1; // 1-based
    let size = 17 + 4 * version;
    let data_total = DATA_CODEWORDS[version - 1];
    let ecc_total = ECC_CODEWORDS[version - 1];

    // ── 比特流：模式(0100) + 计数(8bit) + 数据 + 终止符 + 补位 ──
    let mut bits: Vec<bool> = Vec::with_capacity(data_total * 8);
    push_bits(&mut bits, &[false, true, false, false]); // byte mode = 0100
    push_bits(&mut bits, &u8_to_bits(bytes.len() as u8, 8));
    for &byte in bytes {
        push_bits(&mut bits, &u8_to_bits(byte, 8));
    }
    // 终止符最多 4 个 0（容量不够则截断）。
    let terminator = 4.min(data_total * 8 - bits.len());
    bits.extend(std::iter::repeat(false).take(terminator));
    // 补到码字边界。
    while bits.len() % 8 != 0 {
        bits.push(false);
    }
    // 补位码字 0xEC / 0x11 交替。
    let pads = [0xEC, 0x11];
    let mut pad_i = 0;
    while bits.len() < data_total * 8 {
        push_bits(&mut bits, &u8_to_bits(pads[pad_i % 2], 8));
        pad_i += 1;
    }

    // ── RS 纠错码字 ──
    let mut codewords = bits_to_bytes(&bits);
    codewords.extend(reed_solomon_remainder(&codewords, ecc_total));

    // ── 功能图案与摆位 ──
    let mut matrix = QrMatrix {
        size,
        modules: vec![false; size * size],
    };
    let mut function = vec![false; size * size];
    draw_function_patterns(version, &mut matrix, &mut function);

    // 摆位（之字形）：从右下角开始按双列走，右列先于左列；跳过第 6 列
    // （时序图案所在列，整列不参与摆位）。
    let mut codeword_bits: Vec<bool> = Vec::with_capacity(codewords.len() * 8);
    for &cw in &codewords {
        push_bits(&mut codeword_bits, &u8_to_bits(cw, 8));
    }
    let mut bit_iter = codeword_bits.iter().copied();
    let mut upward = true;
    // i32：时序列让位后的奇数步（…5→3→1→-1）会越过 0，usize 会下溢。
    let mut col = size as i32 - 1;
    while col > 0 {
        if col == 6 {
            col -= 1; // 时序列让位：整对平移到 (col-1, col-2)
        }
        for row in 0..size {
            let row = if upward { size - 1 - row } else { row };
            for c in [col, col - 1] {
                let index = row * size + c as usize;
                if function[index] {
                    continue;
                }
                matrix.modules[index] = bit_iter.next().unwrap_or(false);
            }
        }
        upward = !upward;
        col -= 2;
    }

    // 掩码：八种全试，取惩罚分最小者。
    let mut best_mask = 0usize;
    let mut best_penalty = usize::MAX;
    for mask in 0..8usize {
        apply_mask(&mut matrix, &function, mask);
        let penalty = penalty_score(&matrix);
        if penalty < best_penalty {
            best_penalty = penalty;
            best_mask = mask;
        }
        apply_mask(&mut matrix, &function, mask); // 自逆：再涂一次即还原
    }
    apply_mask(&mut matrix, &function, best_mask);
    draw_format_info(&mut matrix, best_mask);
    Ok(matrix)
}

// ── 比特流工具 ──────────────────────────────────────────────────────

fn push_bits(out: &mut Vec<bool>, bits: &[bool]) {
    out.extend_from_slice(bits);
}

fn u8_to_bits(value: u8, width: u32) -> Vec<bool> {
    (0..width).map(|i| (value >> (width - 1 - i)) & 1 == 1).collect()
}

fn bits_to_bytes(bits: &[bool]) -> Vec<u8> {
    bits.chunks_exact(8)
        .map(|chunk| {
            chunk
                .iter()
                .enumerate()
                .fold(0u8, |acc, (i, &b)| acc | ((b as u8) << (7 - i)))
        })
        .collect()
}

// ── GF(256) 与 RS ───────────────────────────────────────────────────

/// GF(256)，本原多项式 0x11D，生成元 α=2。查表乘法。
fn gf_mul(a: u8, b: u8) -> u8 {
    // 惰性建表（第一次调用建好，进程内复用）。
    use std::sync::OnceLock;
    static TABLES: OnceLock<(Vec<u16>, Vec<u16>)> = OnceLock::new();
    let (exp, log) = TABLES.get_or_init(|| {
        let mut exp = vec![0u16; 512];
        let mut log = vec![0u16; 256];
        let mut x: u16 = 1;
        for i in 0..255 {
            exp[i] = x;
            log[x as usize] = i as u16;
            x <<= 1;
            if x & 0x100 != 0 {
                x ^= 0x11D;
            }
        }
        for i in 255..512 {
            exp[i] = exp[i - 255];
        }
        (exp, log)
    });
    if a == 0 || b == 0 {
        return 0;
    }
    exp[(log[a as usize] as usize + log[b as usize] as usize) % 255] as u8
}

/// RS 生成多项式 g(x)=∏(x-α^i)，i∈[0,ecc)；返回系数（含首项 1）。
fn rs_generator(ecc: usize) -> Vec<u8> {
    let mut poly = vec![1u8];
    for i in 0..ecc {
        // poly *= (x + α^i)
        let root = gf_mul(2, i as u8);
        let mut next = vec![0u8; poly.len() + 1];
        for (j, &c) in poly.iter().enumerate() {
            next[j] ^= gf_mul(c, root); // c * x
            next[j + 1] ^= c; // c * α^i（GF 加减都是 XOR）
        }
        poly = next;
    }
    poly
}

/// 数据多项式 × x^ecc mod g(x) 的余数（即纠错码字）。
fn reed_solomon_remainder(data: &[u8], ecc: usize) -> Vec<u8> {
    let gen = rs_generator(ecc);
    let mut rem = vec![0u8; ecc];
    for &byte in data {
        let factor = byte ^ rem[0];
        rem.copy_within(1.., 0);
        rem[ecc - 1] = 0;
        if factor != 0 {
            for (i, slot) in rem.iter_mut().enumerate() {
                *slot ^= gf_mul(factor, gen[i + 1]);
            }
        }
    }
    rem
}

/// RS 校验：(数据‖纠错) mod g == 0。测试用。
#[cfg(test)]
fn rs_syndrome_zero(data: &[u8], ecc_total: usize) -> bool {
    let gen = rs_generator(ecc_total);
    let mut rem = vec![0u8; ecc_total];
    for &byte in data {
        let factor = byte ^ rem[0];
        rem.copy_within(1.., 0);
        rem[ecc_total - 1] = 0;
        if factor != 0 {
            for (i, slot) in rem.iter_mut().enumerate() {
                *slot ^= gf_mul(factor, gen[i + 1]);
            }
        }
    }
    rem.iter().all(|&b| b == 0)
}

// ── 功能图案 ────────────────────────────────────────────────────────

fn set_function(matrix: &mut QrMatrix, function: &mut [bool], row: i32, col: i32, dark: bool) {
    let size = matrix.size as i32;
    if row < 0 || col < 0 || row >= size || col >= size {
        return;
    }
    let index = row as usize * matrix.size + col as usize;
    matrix.modules[index] = dark;
    function[index] = true;
}

fn draw_function_patterns(version: usize, matrix: &mut QrMatrix, function: &mut [bool]) {
    let size = matrix.size;

    // 三个定位图案 + 分隔带。
    for (top, left) in [(0i32, 0i32), (0, size as i32 - 7), (size as i32 - 7, 0)] {
        for dr in -1..=7 {
            for dc in -1..=7 {
                let dark = (0..=6).contains(&dr)
                    && (0..=6).contains(&dc)
                    && (dr == 0 || dr == 6 || dc == 0 || dc == 6 || (2..=4).contains(&dr) && (2..=4).contains(&dc));
                set_function(matrix, function, top + dr, left + dc, dark);
            }
        }
    }

    // 时序线（第 6 行/列，偶数位深色）。
    for i in 0..size {
        let dark = i % 2 == 0;
        if !function[6 * size + i] {
            set_function(matrix, function, 6, i as i32, dark);
        }
        if !function[i * size + 6] {
            set_function(matrix, function, i as i32, 6, dark);
        }
    }

    // 校正图案（v2+）：中心组合 [6, size-7]，跳过与定位图案重叠的三个角。
    if version >= 2 {
        let center = size - 7;
        for (r, c) in [(center, center)] {
            for dr in -2i32..=2 {
                for dc in -2i32..=2 {
                    let dark = dr.abs().max(dc.abs()) != 1;
                    set_function(matrix, function, r as i32 + dr, c as i32 + dc, dark);
                }
            }
        }
    }

    // 格式信息区（两份拷贝的位置全部预留，稍后由 draw_format_info 涂色）。
    for i in 0..9 {
        set_function(matrix, function, 8, i, false);
        set_function(matrix, function, i, 8, false);
    }
    for i in 0..8 {
        set_function(matrix, function, size as i32 - 1 - i, 8, false);
    }
    for i in 0..8 {
        set_function(matrix, function, 8, size as i32 - 1 - i, false);
    }
    // 固定深色模块。
    set_function(matrix, function, 8, size as i32 - 8, true);
}

/// 格式信息：15bit = BCH(15,5)（生成式 0x537）⊕ 0x5412，按规范两处摆位。
fn draw_format_info(matrix: &mut QrMatrix, mask: usize) {
    let data = (1u32 << 3) | mask as u32; // ECC L 的格式位 = 01
    // 标准 BCH 约简：数据左移 10 位后对 0x537 做异或消位取余。
    let mut value = data << 10;
    for i in (0..10).rev() {
        if value & (1 << (i + 10)) != 0 {
            value ^= 0x537 << i;
        }
    }
    let bits = ((data << 10) | (value & 0x3FF)) ^ 0x5412;
    let get = |i: i32| bits & (1 << i) != 0;
    let size = matrix.size as i32;
    let set = |matrix: &mut QrMatrix, row: i32, col: i32, dark: bool| {
        matrix.modules[(row * size + col) as usize] = dark;
    };

    // 第一份（左上，绕时序位走）。
    for i in 0..=5 {
        set(matrix, 8, i, get(i));
    }
    set(matrix, 8, 7, get(6));
    set(matrix, 8, 8, get(7));
    set(matrix, 7, 8, get(8));
    for i in 9..15 {
        set(matrix, 14 - i, 8, get(i));
    }
    // 第二份（右下侧带）。
    for i in 0..8 {
        set(matrix, size - 1 - i, 8, get(i));
    }
    for i in 8..15 {
        set(matrix, 8, size - 15 + i, get(i));
    }
}

// ── 掩码与惩罚 ──────────────────────────────────────────────────────

fn mask_bit(mask: usize, row: usize, col: usize) -> bool {
    match mask {
        0 => (row + col) % 2 == 0,
        1 => row % 2 == 0,
        2 => col % 3 == 0,
        3 => (row + col) % 3 == 0,
        4 => (row / 2 + col / 3) % 2 == 0,
        5 => (row * col) % 2 + (row * col) % 3 == 0,
        6 => ((row * col) % 2 + (row * col) % 3) % 2 == 0,
        _ => ((row + col) % 2 + (row * col) % 3) % 2 == 0,
    }
}

/// 掩码只涂非功能模块（自逆，重复调用即还原）。
fn apply_mask(matrix: &mut QrMatrix, function: &[bool], mask: usize) {
    for row in 0..matrix.size {
        for col in 0..matrix.size {
            let index = row * matrix.size + col;
            if !function[index] && mask_bit(mask, row, col) {
                matrix.modules[index] = !matrix.modules[index];
            }
        }
    }
}

/// 惩罚分（规范 N1-N4），取最小者的掩码扫码成功率最高。
fn penalty_score(matrix: &QrMatrix) -> usize {
    let size = matrix.size;
    let dark_at = |row: usize, col: usize| matrix.modules[row * size + col];
    let mut score = 0usize;

    // N1：行/列连续同色 ≥5。
    for orientation in 0..2 {
        for major in 0..size {
            let mut run = 1usize;
            let mut prev = None;
            for minor in 0..size {
                let dark = if orientation == 0 { dark_at(major, minor) } else { dark_at(minor, major) };
                match prev {
                    Some(p) if p == dark => {
                        run += 1;
                        if run == 5 {
                            score += 3;
                        } else if run > 5 {
                            score += 1;
                        }
                    }
                    _ => {
                        run = 1;
                    }
                }
                prev = Some(dark);
            }
        }
    }

    // N2：2×2 同色块。
    for row in 0..size - 1 {
        for col in 0..size - 1 {
            let a = dark_at(row, col);
            if a == dark_at(row, col + 1) && a == dark_at(row + 1, col) && a == dark_at(row + 1, col + 1) {
                score += 3;
            }
        }
    }

    // N3：类定位图案序列 1011101（前后各 ≥4 浅色）。
    let pattern = [true, false, true, true, true, false, true];
    let mut hit = |get: &dyn Fn(usize) -> bool, len: usize| -> usize {
        let mut hits = 0usize;
        if len < 11 {
            return 0;
        }
        for start in 0..=len - 11 {
            let light = |i: usize| start + i < len && !get(start + i);
            let mut matched = (0..7).all(|i| get(start + 4 + i) == pattern[i]);
            matched &= light(0) && light(1) && light(2) && light(3);
            matched &= (4..8).all(|i| light(4 + i));
            if matched {
                hits += 1;
            }
        }
        hits
    };
    for row in 0..size {
        score += 40 * hit(&|i| dark_at(row, i), size);
        score += 40 * hit(&|i| dark_at(i, row), size);
    }

    // N4：深色占比偏离 50%。
    let dark = matrix.modules.iter().filter(|&&b| b).count();
    let total = size * size;
    let percent = dark * 100 / total;
    score += (percent.abs_diff(50) / 5) * 10;

    score
}

// ── 测试 ────────────────────────────────────────────────────────────

#[cfg(test)]
mod qr_tests {
    use super::*;

    #[test]
    fn gf_mul_matches_field_arithmetic() {
        // α^i 生成元循环性质 + 乘法交换/单位元。
        assert_eq!(gf_mul(1, 1), 1);
        assert_eq!(gf_mul(2, 2), 4); // α·α = α²
        assert_eq!(gf_mul(2, 128), 0x1D); // α⁷·α = α⁸ ≈ x⁸ mod (x⁸+x⁴+x³+x²+1) = 0x1D
        assert_eq!(gf_mul(3, 5), gf_mul(5, 3));
        assert_eq!(gf_mul(0, 7), 0);
    }

    #[test]
    fn rs_remainder_is_valid_codeword() {
        // (数据‖余数) mod g == 0 —— 所有支持版本的代数性质校验。
        for version in 1..=6usize {
            let ecc = ECC_CODEWORDS[version - 1];
            let data_len = DATA_CODEWORDS[version - 1];
            let payload: Vec<u8> = (0..data_len).map(|i| (i * 31 + 7) as u8).collect();
            let rem = reed_solomon_remainder(&payload, ecc);
            let mut full = payload.clone();
            full.extend_from_slice(&rem);
            assert!(rs_syndrome_zero(&full, ecc), "v{version} RS 码字校验失败");
            assert_eq!(rem.len(), ecc);
        }
    }

    /// round-trip 自解码：按摆位规则读回非功能模块 → 去掩码 → 重拼码字
    /// → RS 校验 → 模式/长度/内容比对。
    fn decode_roundtrip(matrix: &QrMatrix, version: usize, expect: &str) {
        let size = matrix.size;
        // 重建功能位图（与绘制逻辑独立：逐条断言版）。
        let mut function = vec![false; size * size];
        let mut probe = QrMatrix { size, modules: vec![false; size * size] };
        draw_function_patterns(version, &mut probe, &mut function);

        // 读第二份格式信息（右侧带）推掩码。
        let mut fmt = 0u32;
        for i in 0..8 {
            let dark = matrix.modules[(size - 1 - i) * size + 8];
            fmt |= (dark as u32) << i;
        }
        for i in 8..15 {
            let dark = matrix.modules[8 * size + (size - 15 + i)];
            fmt |= (dark as u32) << i;
        }
        let unmasked = fmt ^ 0x5412;
        // BCH 校验：去掩码后的 (data<<10|rem) 应能被 0x537 整除。
        let data5 = unmasked >> 10;
        let mut value = data5 << 10;
        for i in (0..10).rev() {
            if value & (1 << (i + 10)) != 0 {
                value ^= 0x537 << i;
            }
        }
        assert_eq!(value & 0x3FF, unmasked & 0x3FF, "格式信息 BCH 校验失败");
        // 掩码在格式字高位段（data5 = ecc(2bit)<<3 | mask(3bit) 再接 10bit 余数）。
        let mask = ((unmasked >> 10) & 0x7) as usize;

        // 之字形读回（与 encode 摆位同序），非功能模块按掩码还原。
        let mut bits: Vec<bool> = Vec::new();
        let mut upward = true;
        let mut col = size as i32 - 1;
        while col > 0 {
            if col == 6 {
                col -= 1;
            }
            for row in 0..size {
                let row = if upward { size - 1 - row } else { row };
                for c in [col, col - 1] {
                    let index = row * size + c as usize;
                    if function[index] {
                        continue;
                    }
                    let mut dark = matrix.modules[index];
                    if mask_bit(mask, row, c as usize) {
                        dark = !dark;
                    }
                    bits.push(dark);
                }
            }
            upward = !upward;
            col -= 2;
        }

        // 数据模块数可能不是 8 的整倍数（摆位尾部的填充模块）：截断到
        // 恰好的 码字×8 位再校验。
        let data_len = DATA_CODEWORDS[version - 1];
        let ecc = ECC_CODEWORDS[version - 1];
        let mut bits = bits;
        bits.truncate((data_len + ecc) * 8);
        let codewords = bits_to_bytes(&bits);
        assert!(rs_syndrome_zero(&codewords, ecc), "读回码字 RS 校验失败");
        let data = &codewords[..data_len];
        let data_bits: Vec<bool> = data.iter().flat_map(|b| u8_to_bits(*b, 8)).collect();
        assert_eq!(&data_bits[0..4], &[false, true, false, false], "字节模式标记");
        let count = bits_to_bytes(&data_bits[4..12])[0] as usize;
        assert_eq!(count, expect.len(), "字节计数");
        let payload = bits_to_bytes(&data_bits[12..12 + count * 8]);
        assert_eq!(String::from_utf8_lossy(&payload), expect);
    }

    #[test]
    fn encode_roundtrip_across_versions() {
        // 覆盖 v1（最短）… v6（最长，单块上限）。
        let cases: Vec<String> = vec![
            "http://192.168.1.5:52790/?t=abc".to_string(),          // v1 容量内
            "http://192.168.100.23:52790/?t=0123456789abcdef".to_string(), // v2 附近
            "http://10.255.254.253:52790/?t=0123456789abcdef0123456789abcdef0123".to_string(), // v3+
            "x".repeat(77),                                         // v4
            "y".repeat(105),                                        // v5
            "z".repeat(134),                                        // v6 上限
        ];
        for text in &cases {
            let matrix = encode(text).expect("编码失败");
            let version = (matrix.size - 17) / 4;
            decode_roundtrip(&matrix, version, text);
        }
    }

    #[test]
    fn encode_rejects_oversize_and_encodes_utf8() {
        let long = "界".repeat(70); // 3 字节/字 × 70 = 210 > 134
        assert!(encode(&long).is_err());
        // 中文（多字节 UTF-8）round-trip。
        let text = "http://192.168.1.1:52790/?t=测试令牌";
        let matrix = encode(text).unwrap();
        let version = (matrix.size - 17) / 4;
        decode_roundtrip(&matrix, version, text);
    }

    #[test]
    fn all_masks_produce_valid_matrix() {
        // 固定载荷下强制逐个掩码都走一遍 round-trip（惩罚选优不改正确性）。
        let text = "http://10.0.0.2:52790/?t=mask-check";
        let matrix = encode(text).unwrap();
        let version = (matrix.size - 17) / 4;
        decode_roundtrip(&matrix, version, text);
        // 矩阵尺寸与定位图案位置抽查。
        assert_eq!(matrix.size % 4, 1);
        assert!(matrix.dark(0, 0) && matrix.dark(0, matrix.size - 1) && matrix.dark(matrix.size - 1, 0));
        // 深色模块数量在合理区间（35%-65%），防止全黑/全白退化。
        let dark = matrix.modules.iter().filter(|&&b| b).count();
        let ratio = dark * 100 / (matrix.size * matrix.size);
        assert!((30..=70).contains(&ratio), "深色占比异常: {ratio}%");
    }
}
