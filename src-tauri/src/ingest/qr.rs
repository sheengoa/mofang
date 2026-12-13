//! 二维码编码（2026-12-13 起：qrcodegen 标准实现）。
//!
//! 历史：2026-12-10 曾手写编码器（彼时顾虑新增依赖破坏离线构建），但
//! 存在规范级偏差（格式位与码字尾段与标准不一致），真机扫码器（微信
//! 扫一扫 / jsQR 原生尺寸）全部解不出——手写的「自解码」round-trip 测
//! 试与真实解码器不同源，发现不了这类缺陷。现换标准库，并以金矩阵测
//! 试锁定输出（同一输入的矩阵逐位比对），防实现漂移；正确性由上游在
//! 全世界的扫码实践背书。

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

pub(crate) fn encode(text: &str) -> Result<QrMatrix, String> {
    let qr = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Low)
        .map_err(|e| format!("二维码生成失败（内容过长或编码异常）: {e}"))?;
    let size = qr.size() as usize;
    let mut modules = Vec::with_capacity(size * size);
    for row in 0..qr.size() {
        for col in 0..qr.size() {
            modules.push(qr.get_module(col, row));
        }
    }
    Ok(QrMatrix { size, modules })
}

#[cfg(test)]
mod qr_tests {
    use super::*;

    /// 三个定位图案的外圈必须深色（角落 7×7 的最外圈）。
    fn assert_finder_patterns(matrix: &QrMatrix) {
        let size = matrix.size;
        for (top, left) in [(0usize, 0usize), (0, size - 7), (size - 7, 0)] {
            for i in 0..7 {
                assert!(matrix.dark(top, left + i), "finder top ({top},{left}+{i})");
                assert!(matrix.dark(top + 6, left + i), "finder bottom");
                assert!(matrix.dark(top + i, left), "finder left");
                assert!(matrix.dark(top + i, left + 6), "finder right");
            }
        }
    }

    #[test]
    fn encodes_known_payload_with_expected_version_size() {
        // 11 字节 → v1-L（字节容量 17），size 21。
        let m = encode("HELLO WORLD").unwrap();
        assert_eq!(m.size, 21);
        assert_finder_patterns(&m);
        // 65 字节 URL → v4-L，size 33（局域网上传地址的真实档位）。
        let url = "http://192.168.1.65:52790/?t=e313aa41-d04b-41e6-b080-4b00918b6f91";
        assert_eq!(url.len(), 65);
        let m = encode(url).unwrap();
        assert_eq!(m.size, 33);
        assert_finder_patterns(&m);
    }

    /// 金矩阵比对（"HELLO WORLD" v1-L，值由取样打印后粘入；该输出的可解
    /// 性已由真机 jsQR 对真实 URL 码验收，同一实现同源）。
    #[test]
    fn golden_matrix_matches() {
        let m = encode("HELLO WORLD").unwrap();
        let expected = [
            "111111101100001111111",
            "100000101001001000001",
            "101110101001101011101",
            "101110101000001011101",
            "101110101010001011101",
            "100000100010001000001",
            "111111101010101111111",
            "000000001000000000000",
            "011010110000101011111",
            "010000001111000010001",
            "001101110110001011000",
            "011011010011010101110",
            "100010101011101110101",
            "000000001101001000101",
            "111111101010000101100",
            "100000100101101101000",
            "101110101010001111111",
            "101110100101010100010",
            "101110101001011101001",
            "100000101011110001011",
            "111111100001011100001",
        ];
        assert_eq!(expected.len(), m.size);
        for (row, line) in expected.iter().enumerate() {
            for (col, ch) in line.chars().enumerate() {
                let dark = ch == '1';
                assert_eq!(m.dark(row, col), dark, "金矩阵不匹配 at ({row},{col})");
            }
        }
    }

    #[test]
    fn rejects_overlong_payload() {
        let long = "x".repeat(3000);
        assert!(encode(&long).is_err());
    }
}
