use anyhow::{bail, Result};

/// Format CRC16-CCITT (False/0xFFFF) as uppercase 4-digit hexadecimal string.
pub fn format_crc16(data: &[u8]) -> String {
    let mut crc: u16 = 0xFFFF;
    for &byte in data {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    format!("{:04X}", crc)
}

/// Convert accented Vietnamese characters into unaccented uppercase/lowercase ASCII equivalents.
pub fn strip_vietnamese_accents(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let mapped = match c {
            'a' | 'á' | 'à' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ấ'
            | 'ầ' | 'ẩ' | 'ẫ' | 'ậ' => 'a',
            'A' | 'Á' | 'À' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ắ' | 'Ằ' | 'Ẳ' | 'Ẵ' | 'Ặ' | 'Â' | 'Ấ'
            | 'Ầ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'A',
            'd' | 'đ' => 'd',
            'D' | 'Đ' => 'D',
            'e' | 'é' | 'è' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ế' | 'ề' | 'ể' | 'ễ' | 'ệ' => {
                'e'
            }
            'E' | 'É' | 'È' | 'Ẻ' | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ế' | 'Ề' | 'Ể' | 'Ễ' | 'Ệ' => {
                'E'
            }
            'i' | 'í' | 'ì' | 'ỉ' | 'ĩ' | 'ị' => 'i',
            'I' | 'Í' | 'Ì' | 'Ỉ' | 'Ĩ' | 'Ị' => 'I',
            'o' | 'ó' | 'ò' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ớ'
            | 'ờ' | 'ở' | 'ỡ' | 'ợ' => 'o',
            'O' | 'Ó' | 'Ò' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ố' | 'Ồ' | 'Ổ' | 'Ỗ' | 'Ộ' | 'Ơ' | 'Ớ'
            | 'Ờ' | 'Ở' | 'Ỡ' | 'Ợ' => 'O',
            'u' | 'ú' | 'ù' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự' => {
                'u'
            }
            'U' | 'Ú' | 'Ù' | 'Ủ' | 'Ũ' | 'Ụ' | 'Ư' | 'Ứ' | 'Ừ' | 'Ử' | 'Ữ' | 'Ự' => {
                'U'
            }
            'y' | 'ý' | 'ỳ' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
            'Y' | 'Ý' | 'Ỳ' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'Y',
            other => other,
        };
        out.push(mapped);
    }
    out
}

/// Sanitize transfer memo according to VietQR / NAPAS guidelines:
/// Strips Vietnamese accents, retains alphanumeric and safe punctuation (`-`, `_`, space),
/// collapses multiple spaces and truncates to `max_len`.
pub fn sanitize_vietqr_memo(memo: &str, max_len: usize) -> String {
    let unaccented = strip_vietnamese_accents(memo);
    let mut cleaned = String::with_capacity(unaccented.len());
    for c in unaccented.chars() {
        if c.is_ascii_alphanumeric() || c == ' ' || c == '-' || c == '_' {
            cleaned.push(c);
        }
    }
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    let joined = words.join(" ");
    let limit = max_len.clamp(1, 50);
    if joined.len() > limit {
        joined[..limit].trim_end().to_string()
    } else {
        joined
    }
}

/// Sanitize account beneficiary name:
/// Strips accents, forces uppercase ASCII, limits to 25 chars per EMVCo Tag 59 guidelines.
pub fn sanitize_vietqr_name(name: &str) -> String {
    let unaccented = strip_vietnamese_accents(name).to_ascii_uppercase();
    let mut cleaned = String::with_capacity(unaccented.len());
    for c in unaccented.chars() {
        if c.is_ascii_alphanumeric() || c == ' ' {
            cleaned.push(c);
        }
    }
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    let joined = words.join(" ");
    if joined.len() > 25 {
        joined[..25].trim_end().to_string()
    } else {
        joined
    }
}

/// Tag 38 contains 44 bytes of fixed fields plus the account. A TLV length has
/// two digits, so reject overflow rather than emitting a three-digit length.
/// Do not strip characters: that could create a different, valid recipient.
pub fn validate_vietqr_account(account: &str) -> Result<&str> {
    if !(1..=55).contains(&account.len()) || !account.bytes().all(|c| c.is_ascii_alphanumeric()) {
        bail!("Account must contain 1 to 55 ASCII letters or digits");
    }
    Ok(account)
}

/// Legacy display helper. Invalid identifiers never become a partial account.
pub fn sanitize_vietqr_account(account: &str) -> String {
    validate_vietqr_account(account)
        .unwrap_or_default()
        .to_owned()
}

/// Receiving institutions: (BIN, canonical code, other accepted aliases).
/// Not the same thing as the list of payer apps with launch links.
pub const VIETQR_BANKS: &[(&str, &str, &[&str])] = &[
    ("970436", "VCB", &["VIETCOMBANK"]),
    ("970415", "ICB", &["CTG", "VIETINBANK"]),
    ("970418", "BIDV", &["BID"]),
    ("970405", "VBA", &["AGRI", "AGRIBANK", "VARB", "VBARD"]),
    ("970407", "TCB", &["TECHCOMBANK"]),
    ("970416", "ACB", &[]),
    ("970432", "VPB", &["VPBANK"]),
    ("970422", "MB", &["MBB", "MBBANK"]),
    ("970423", "TPB", &["TIENPHONG", "TPBANK"]),
    ("970403", "STB", &["SACOMBANK"]),
    ("970437", "HDB", &["HDBANK"]),
    ("970441", "VIB", &[]),
    ("970443", "SHB", &[]),
    ("970426", "MSB", &["MARITIMEBANK"]),
    ("970448", "OCB", &[]),
    ("970431", "EIB", &["EXIMBANK"]),
    ("970449", "LPB", &["LIENVIETPOSTBANK", "LPBANK"]),
    ("970440", "SEAB", &["SEABANK"]),
    ("970454", "VCCB", &["BVBANK", "VIETCAPITALBANK"]),
    ("546034", "CAKE", &[]),
    ("963388", "TIMO", &[]),
    ("970429", "SCB", &[]),
    ("970425", "ABB", &["ABBANK"]),
    ("970409", "BAB", &["BACABANK"]),
    ("970438", "BVB", &["BAOVIET", "BAOVIETBANK"]),
    ("970444", "CBB", &["CBBANK"]),
    ("970408", "GPB", &["GPBANK"]),
    ("970452", "KLB", &["KIENLONGBANK"]),
    ("970428", "NAB", &["NAMA", "NAMABANK"]),
    ("970419", "NCB", &[]),
    ("970414", "MBV", &["OCEANBANK"]),
    ("970430", "PGB", &["PGBANK"]),
    ("970412", "PVCB", &["PVCOMBANK"]),
    ("970400", "SGB", &["SAIGONBANK", "SGICB"]),
    ("970427", "VAB", &["VIETA", "VIETABANK"]),
    ("970433", "VIETBANK", &[]),
    ("970446", "COOPBANK", &[]),
    ("546035", "Ubank", &[]),
    ("970406", "Vikki", &[]),
    ("999888", "VBSP", &[]),
    (
        "971005",
        "VTLMONEY",
        &["VIETTEL", "VIETTELMONEY", "VIETTELPAY"],
    ),
    ("971011", "VNPTMONEY", &["VNPT"]),
    ("971025", "MOMO", &[]),
    ("971101", "ZALOPAY", &["ZALO"]),
    ("971133", "PVDB", &[]),
    ("977777", "MAFC", &[]),
    ("422589", "CIMB", &[]),
    ("796500", "DBS", &[]),
    ("970442", "HLBVN", &["HONGLLEONG", "HONGLEONG"]),
    ("458761", "HSBC", &[]),
    ("970455", "IBKHN", &[]),
    ("970456", "IBKHCM", &[]),
    ("970434", "IVB", &["INDOVINABANK"]),
    ("801011", "NHB", &["NONGHYUP"]),
    ("970439", "PBVN", &["PUBLICBANK"]),
    ("970410", "SCVN", &["STANDARDCHARTERED"]),
    ("970424", "SHBVN", &["SHINHAN", "SHINHANBANK"]),
    ("970458", "UOB", &["UNITEDOVERSEAS"]),
    ("970421", "VRB", &[]),
    ("970457", "WVN", &["WOORI", "WOORIBANK"]),
    ("970462", "KBHN", &[]),
    ("970463", "KBHCM", &[]),
    ("668888", "KBANK", &[]),
    ("533948", "CITIBANK", &[]),
    ("970466", "KEBHANAHCM", &[]),
    ("970467", "KEBHANAHN", &[]),
];

/// Return the bank BIN and canonical code for a supported code, BIN, or alias.
pub fn resolve_bank(code: &str) -> Option<(&'static str, &'static str)> {
    let key = code.trim();
    VIETQR_BANKS.iter().find_map(|&(bin, canonical, aliases)| {
        (bin == key
            || canonical.eq_ignore_ascii_case(key)
            || aliases.iter().any(|alias| alias.eq_ignore_ascii_case(key)))
        .then_some((bin, canonical))
    })
}

pub fn bank_code_to_bin(code: &str) -> Option<&'static str> {
    resolve_bank(code).map(|(bin, _)| bin)
}

/// Unknown banks have a generic display label only, not a usable BIN.
pub fn normalize_bank_code_for_qr(code: &str) -> &'static str {
    resolve_bank(code).map_or("VIETQR", |(_, label)| label)
}

/// EMVCo TLV: two numeric tag digits, two length digits, then the value.
#[inline]
pub fn emvco_tlv(tag: &str, val: &str) -> Result<String> {
    if tag.len() != 2 || !tag.bytes().all(|b| b.is_ascii_digit()) || !(1..=99).contains(&val.len())
    {
        bail!("Invalid EMVCo tag or length");
    }
    Ok(format!("{tag}{:02}{val}", val.len()))
}

/// Build standard VietQR (NAPAS247) payload string with CRC16 checksum.
pub fn build_vietqr_payload(
    bank_code: &str,
    account: &str,
    amount: i64,
    memo: Option<&str>,
    account_name: Option<&str>,
) -> Result<String> {
    let bin = bank_code_to_bin(bank_code)
        .ok_or_else(|| anyhow::anyhow!("Unsupported or unknown bank code: {bank_code}"))?;

    let clean_acc = validate_vietqr_account(account)?;
    if amount < 0 {
        bail!("Amount cannot be negative");
    }

    // EMVCo Tag 38 (Merchant Account Information)
    let tag_guid = emvco_tlv("00", "A000000727")?;
    let tag_bin = emvco_tlv("00", bin)?;
    let tag_acc = emvco_tlv("01", clean_acc)?;
    let tag_napas_sub = format!("{}{}", tag_bin, tag_acc);
    let tag_napas = emvco_tlv("01", &tag_napas_sub)?;
    let tag_service = emvco_tlv("02", "QRIBFTTA")?;
    let tag38_val = format!("{}{}{}", tag_guid, tag_napas, tag_service);
    let tag38 = emvco_tlv("38", &tag38_val)?;

    let tag00 = emvco_tlv("00", "01")?; // Format Indicator: 01
    let tag01 = if amount > 0 {
        emvco_tlv("01", "12")? // Dynamic QR (one-time specific amount)
    } else {
        emvco_tlv("01", "11")? // Static QR
    };
    let tag53 = emvco_tlv("53", "704")?; // Currency: VND (704)
    let tag58 = emvco_tlv("58", "VN")?; // Country code: VN

    let tag54 = if amount > 0 {
        emvco_tlv("54", &amount.to_string())?
    } else {
        String::new()
    };

    let tag59 = if let Some(raw_name) = account_name {
        let clean_name = sanitize_vietqr_name(raw_name);
        if !clean_name.is_empty() {
            emvco_tlv("59", &clean_name)?
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    let tag62 = if let Some(m) = memo {
        let clean_memo = sanitize_vietqr_memo(m, 50);
        if !clean_memo.is_empty() {
            let sub08 = emvco_tlv("08", &clean_memo)?;
            emvco_tlv("62", &sub08)?
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    let payload_prefix = format!(
        "{}{}{}{}{}{}{}{}6304",
        tag00, tag01, tag38, tag53, tag54, tag58, tag59, tag62
    );

    let crc = format_crc16(payload_prefix.as_bytes());
    Ok(format!("{}{}", payload_prefix, crc))
}

/// Extract bank BIN (6 digits) from EMVCo Tag 38 -> Sub-tag 01 -> Sub-tag 00 if present.
pub fn extract_bin_from_emvco(qr_data: &str) -> Option<&str> {
    let mut rest = qr_data.trim();
    while rest.len() >= 4 {
        let tag = rest.get(..2)?;
        let len: usize = rest.get(2..4)?.parse().ok()?;
        rest = rest.get(4..)?;
        let val = rest.get(..len)?;
        rest = rest.get(len..)?;
        if tag == "38" {
            let mut t38 = val;
            while t38.len() >= 4 {
                let Some(st) = t38.get(..2) else { break };
                let Some(slen) = t38.get(2..4).and_then(|s| s.parse::<usize>().ok()) else {
                    break;
                };
                let Some(after_hdr) = t38.get(4..) else {
                    break;
                };
                let Some(sval) = after_hdr.get(..slen) else {
                    break;
                };
                t38 = after_hdr.get(slen..).unwrap_or("");
                if st == "01" {
                    let mut t01 = sval;
                    while t01.len() >= 4 {
                        let Some(sst) = t01.get(..2) else { break };
                        let Some(sslen) = t01.get(2..4).and_then(|s| s.parse::<usize>().ok())
                        else {
                            break;
                        };
                        let Some(after_sub) = t01.get(4..) else {
                            break;
                        };
                        let Some(ssval) = after_sub.get(..sslen) else {
                            break;
                        };
                        t01 = after_sub.get(sslen..).unwrap_or("");
                        if sst == "00" && !ssval.trim().is_empty() {
                            return Some(ssval.trim());
                        }
                    }
                }
            }
        }
    }
    None
}

/// Automatically determine short bank brand label from EMVCo content.
pub fn detect_qr_center_label(content: &str) -> &'static str {
    let trimmed = content.trim();
    if trimmed.starts_with("000201") {
        if let Some(bin) = extract_bin_from_emvco(trimmed) {
            return normalize_bank_code_for_qr(bin);
        }
        return "VIETQR";
    }
    "PAY"
}

/// Return brand RGB color tuple for the bank code.
pub fn qr_center_badge_brand_color(label: &str) -> (u8, u8, u8) {
    match label.trim().to_ascii_uppercase().as_str() {
        "VCB" => (0, 114, 54), // Vietcombank Forest Green (#007236)
        "MB" | "ACB" | "ICB" | "VIB" | "SHB" | "STB" | "BVB" | "CBB" | "GPB" | "KLB" | "MBV"
        | "PVCB" | "SGB" | "VAB" | "UOB" | "WVN" | "DBS" | "CIMB" => {
            (24, 73, 214) // Royal Banking Blue (#1849D6)
        }
        "TCB" | "VBA" | "MSB" | "HDB" | "SCB" | "LPB" | "NCB" | "HSBC" => {
            (209, 25, 32) // Techcombank / Agribank Crimson Red (#D11920)
        }
        "BIDV" | "ABB" | "SEAB" => (0, 107, 104), // BIDV Emerald Teal (#006B68)
        "VPB" | "OCB" | "BAB" => (0, 138, 69),    // VPBank / OCB Vibrant Green (#008A45)
        "TPB" | "TIMO" => (109, 40, 217),         // TPBank / Timo Royal Purple (#6D28D9)
        "CAKE" | "MOMO" => (216, 27, 96),         // MoMo / Cake Magenta Pink (#D81B60)
        "EIB" | "VCCB" | "NAB" | "PGB" => (2, 132, 199), // Eximbank / Nam A Ocean Blue (#0284C7)
        _ => (5, 122, 85),                        // Default VietQR Emerald (#057A55)
    }
}

/// Return full friendly Vietnamese bank name for display.
pub fn bank_display_name(code: &str) -> &'static str {
    match normalize_bank_code_for_qr(code) {
        "TPB" => "TPBank (Tien Phong)",
        "VCB" => "Vietcombank (Ngoai Thuong)",
        "MB" => "MB Bank (Quan Doi)",
        "TCB" => "Techcombank (Ky Thuong)",
        "BIDV" => "BIDV (Dau tu & Phat trien)",
        "ICB" => "VietinBank (Cong Thuong)",
        "VPB" => "VPBank (Viet Nam Thinh Vuong)",
        "ACB" => "ACB (A Chau)",
        "VBA" => "Agribank (Nong Nghiep & PTNT)",
        "VIB" => "VIB (Quoc Te)",
        "SHB" => "SHB (Sai Gon - Ha Noi)",
        "STB" => "Sacombank (Sai Gon Thuong Tin)",
        "MSB" => "MSB (Hang Hai)",
        "OCB" => "OCB (Phuong Dong)",
        "HDB" => "HDBank (Phat trien TP.HCM)",
        "LPB" => "LPBank (Loc Phat)",
        "SEAB" => "SeABank (Dong Nam A)",
        "CAKE" => "CAKE by VPBank",
        "TIMO" => "Timo by BVBank",
        "VCCB" => "BVBank (Ban Viet)",
        "ABB" => "ABBank (An Binh)",
        "EIB" => "Eximbank (Xuat Nhap Khau)",
        "NAB" => "Nam A Bank (Nam A)",
        "NCB" => "NCB (Quoc Dan)",
        "BVB" => "BaoViet Bank (Bao Viet)",
        "KLB" => "KienlongBank (Kien Long)",
        "PVCB" => "PVcomBank (Dai Chung)",
        "SGB" => "Saigonbank (Sai Gon Cong Thuong)",
        "VAB" => "VietABank (Viet A)",
        "WVN" => "Woori Bank Vietnam",
        "SHBVN" => "Shinhan Bank Vietnam",
        "HSBC" => "HSBC Vietnam",
        "CIMB" => "CIMB Bank Vietnam",
        "VIETQR" => "Ngan Hang 24/7 (VietQR)",
        label => label,
    }
}

/// Format bank account string with readable spaces or optional masking.
pub fn format_bank_account_spaced(account: &str, full_acc: bool) -> String {
    let clean = sanitize_vietqr_account(account);
    if clean.is_empty() {
        return String::new();
    }
    if !full_acc && clean.len() >= 8 {
        let prefix = &clean[..4];
        let suffix = &clean[clean.len() - 3..];
        return format!("{} **** {}", prefix, suffix);
    }
    // Group characters into readable 4-digit chunks
    let mut chunks = Vec::new();
    let mut chars = clean.chars().peekable();
    while chars.peek().is_some() {
        let chunk: String = chars.by_ref().take(4).collect();
        chunks.push(chunk);
    }
    chunks.join(" ")
}

/// Format amount into standard Vietnamese currency string (e.g. `50.000 VND`).
pub fn format_vnd_amount(amount: i64) -> String {
    if amount <= 0 {
        return String::new();
    }
    let s = amount.to_string();
    let mut res = String::new();
    let len = s.len();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            res.push('.');
        }
        res.push(c);
    }
    format!("{} VND", res)
}
