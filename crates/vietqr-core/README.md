# VietQR Core

Thu vien Rust tao chuoi VietQR va PNG den trang trong tien trinh cua ban.
Khong can Studio, dich vu HTTP, tai khoan hoac ket noi ngan hang luc chay.
Thu vien khong tra cuu chu tai khoan, chuyen tien hay xac nhan giao dich.

## Cai vao du an Rust

Giai nen ZIP SDK vao thu muc du an (cung cap voi Cargo.toml cua ung dung).
Thu muc `vietqr-core-0.1.0` sau khi giai nen phai chua Cargo.toml cua SDK.
Them vao Cargo.toml cua ung dung:

```toml
[dependencies]
vietqr-core = { path = "vietqr-core-0.1.0" }
```

Neu lam viec tu ban clone repo, dung duong dan den `crates/vietqr-core` thay cho duong dan tren. Cargo tai cac dependency thong thuong khi build lan dau; khi chay khong can ket noi ngoai.

```rust
use vietqr_core::{build_vietqr_payload, render_vietqr_png};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Du lieu minh hoa, khong dung de chuyen tien.
    let account = "000123456789"; // Chuoi, de giu so 0 dau
    let payload = build_vietqr_payload("VCB", account, 150_000, Some("DH123"), None)?;
    let png = render_vietqr_png("VCB", account, 150_000, Some("DH123"), None)?;
    println!("{payload}");
    std::fs::write("vietqr.png", png)?;
    Ok(())
}
```

So tien la VND nguyen. Truyen `0` de nguoi chuyen tu nhap so tien.
Ten nguoi nhan (neu cung cap) chi la du lieu do ung dung truyen vao, khong phai ten da xac minh.
Muon co Studio, API, logo, preset va Halftone, dung ban VietQR Service Full.
