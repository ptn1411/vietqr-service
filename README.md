# VietQR Service & Web Studio (Rust Native)

## Chon ban phu hop

- **VietQR Service Full:** chay nhu ung dung doc lap, giu nguyen Web Studio, API, logo, mau in va Halftone. Xem cac goi Windows/Linux ben duoi.
- **VietQR Core SDK (Rust):** nhung truc tiep vao du an Rust de tao chuoi VietQR va anh PNG den trang. Khong can chay server. Xem [huong dan cai va vi du](crates/vietqr-core/README.md).


<p align="center">
  <a href="https://github.com/ptn1411/vietqr-service/releases"><img src="https://img.shields.io/github/v/release/ptn1411/vietqr-service?color=047857" alt="Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-0284c7.svg" alt="License: MIT"></a>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-stable-ea580c.svg" alt="Rust stable"></a>
</p>

Dịch vụ Rust tạo QR chuyển khoản VietQR từ ngân hàng, tài khoản, số tiền và nội dung. Web Studio, trang hướng dẫn thanh toán trên điện thoại và các API nằm trong cùng một binary. Không cần Node.js hay cơ sở dữ liệu để chạy.

**Tạo QR không đồng nghĩa đã nhận tiền.** Dịch vụ không tra cứu chủ tài khoản, không chuyển tiền và không xác nhận thanh toán. Cửa hàng phải đối soát bằng nguồn giao dịch riêng trước khi giao hàng.

## Tính năng và lưu ý nâng cấp

- Tạo ảnh PNG với logo, chân trang, mẫu standee hoặc mã vuông. QR Halftone chia mỗi ô thành lưới 3 × 3, hỗ trợ Floyd-Steinberg, Atkinson, Bayer và Threshold, màu tùy chọn, màu ngân hàng hoặc ảnh gốc.
- Phân biệt **ngân hàng nhận tiền** (mã ngân hàng/BIN) với **ứng dụng của người chuyển** (`GET /api/banks`). Link có thể mở ứng dụng; khả năng điền sẵn phụ thuộc thiết bị và ứng dụng.
- **Thay đổi so với v0.2.0:** phải truyền người nhận hợp lệ. Máy chủ không điền tài khoản mẫu khi thiếu dữ liệu. Mặc định chỉ lắng nghe cục bộ; không có tài khoản quản trị mặc định. Xuất JSON không đăng ký preset trên máy chủ.
- Các hướng dẫn dưới đây áp dụng cho mã hiện tại. Nếu dùng bản tải sẵn, xem README đi kèm đúng phiên bản.

---

## 📦 Tải Về & Khởi Chạy Ngay (Pre-built Binaries)

Không cần cài đặt Rust hay Node.js! Tải file nhị phân biên dịch sẵn từ trang [GitHub Releases](https://github.com/ptn1411/vietqr-service/releases):

| Hệ điều hành | Kiến trúc | Tên file | Mô tả |
| :--- | :--- | :--- | :--- |
| **Windows** | x86_64 / amd64 | `vietqr-service-*-windows-amd64.zip` | Chạy trực tiếp trên Windows 10/11, Windows Server |
| **Linux (glibc)** | x86_64 / amd64 | `vietqr-service-*-linux-amd64.tar.gz` | Ubuntu, Debian, CentOS, AlmaLinux, Fedora |
| **Linux (Static)** | x86_64 / amd64 | `vietqr-service-*-linux-musl-amd64.tar.gz` | Bản build cho mục tiêu x86_64-unknown-linux-musl |

### 1. Trên Windows
1. Tải file `.zip` từ mục [Releases](https://github.com/ptn1411/vietqr-service/releases).
2. Giải nén và nhấp đúp file `vietqr-service.exe` (hoặc chạy trong PowerShell: `.\vietqr-service.exe`).
3. Mở trình duyệt truy cập: `http://127.0.0.1:8090`.

### 2. Trên Linux x86_64

Chọn tag **đã phát hành** trên GitHub, đặt biến `TAG` trong Bash (gồm cả chữ `v`), rồi chạy trong thư mục trống. Dùng `linux-musl-amd64` thay `linux-amd64` nếu cần bản musl.

```bash
(
  set -eu
  : "${TAG:?Hãy đặt TAG theo phiên bản trên GitHub Releases}"
  pkg="vietqr-service-${TAG}-linux-amd64"
  base="https://github.com/ptn1411/vietqr-service/releases/download/${TAG}"
  curl -fLO "$base/$pkg.tar.gz"
  curl -fLO "$base/SHA256SUMS.txt"
  awk -v file="$pkg.tar.gz" '$2==file { print }' SHA256SUMS.txt | sha256sum -c -
  tar -xzf "$pkg.tar.gz"
  "./$pkg/vietqr-service"
)
```

### 3. Cấu hình máy chủ

| Biến | Mặc định | Cách dùng |
| :--- | :--- | :--- |
| `BIND_ADDR` | `127.0.0.1` | Địa chỉ IP v4/v6, không gồm cổng. Chỉ đặt IP LAN cụ thể khi cần truy cập nội bộ. |
| `PORT` | `8090` | Cổng HTTP. |
| `CORS_ORIGIN` | Không bật CORS | Khi frontend khác nguồn, chỉ cho phép một origin chính xác, ví dụ `https://studio.example.com` (không có dấu `/` cuối). |
| `ADMIN_USER`, `ADMIN_PASSWORD` | Không có | Phải cấu hình cả tên đăng nhập và mật khẩu riêng tối thiểu 12 byte để bật đăng nhập quản trị. |

Mở `http://127.0.0.1:8090/` trên cùng máy. Kiểm tra tiến trình bằng `GET /healthz` và khả năng nhận yêu cầu bằng `GET /readyz`. Các đường dẫn này không xác minh được ngân hàng hoặc khả năng quét ảnh. Nhấn Ctrl+C hoặc gửi SIGTERM trên Linux để dừng sau khi xử lý yêu cầu đang chạy.

CORS chỉ giới hạn quyền đọc phản hồi trong trình duyệt, **không** thay thế xác thực hay tường lửa. Giữ cổng HTTP sau reverse proxy HTTPS, giới hạn mạng truy cập quản trị và đặt giới hạn tốc độ ở proxy. Không lưu query string, nội dung đơn hay header xác thực vào log. Không công khai một địa chỉ loopback cho khách; dùng tên miền HTTPS của proxy cho liên kết chia sẻ.

### 4. Chạy bằng systemd trên Linux

Từ thư mục đã giải nén, cài binary do root sở hữu. Ví dụ dưới đây dùng tài khoản không đăng nhập `vietqr` (chỉ tạo nếu chưa có):

```bash
sudo useradd --system --no-create-home --shell /usr/sbin/nologin vietqr
sudo install -o root -g root -m 0755 vietqr-service /usr/local/bin/vietqr-service
```

Tạo `/etc/systemd/system/vietqr.service`:

```ini
[Unit]
Description=VietQR Service
After=network.target

[Service]
Type=simple
User=vietqr
ExecStart=/usr/local/bin/vietqr-service
Environment=BIND_ADDR=127.0.0.1
Environment=PORT=8090
EnvironmentFile=-/etc/vietqr-service.env
Restart=on-failure
RestartSec=3
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectHome=true
UMask=0077

[Install]
WantedBy=multi-user.target
```

Chỉ khi cần nạp mẫu, tạo `/etc/vietqr-service.env` thuộc root, quyền `0600`. Điền từng dòng `ADMIN_USER=...` và `ADMIN_PASSWORD=...` bằng giá trị riêng, không lưu vào Git. Khởi động lại dịch vụ sau khi thay đổi cấu hình.

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now vietqr
curl -fsS http://127.0.0.1:8090/readyz
```

---

## 🌟 Tính Năng Nổi Bật

1. **Chuẩn VietQR EMVCo / NAPAS247**:
   - Có danh mục mã và BIN của hơn 65 ngân hàng và tổ chức tài chính Việt Nam (Vietcombank, TPBank, MB, Techcombank, BIDV, Agribank, ACB, VPBank, Timo, CAKE...).
   - Khử dấu tiếng Việt, chuẩn hóa thông tin người thụ hưởng, giới hạn độ dài an toàn theo chuẩn EMVCo Tag 59 và Tag 62.
   - Tính toán mã kiểm tra CRC16-CCITT (False/0xFFFF) tức thì.

2. **Mẫu Standee & SePay Chuẩn Đồ Họa Cao Cấp**:
   - Tích hợp endpoint `/img` hỗ trợ các tham số kiểu SePay: `bank`, `acc`, `template`, `amount`, `des`, `name`.
   - Hỗ trợ các mẫu template phong phú:
     - `template=ptn`: Mẫu thương hiệu SePay Full Color với logo PTN emblem cao cấp, dải logo Napas 24/7, TPBank & VietQR sắc nét.
     - `template=sepay`: Mẫu chuẩn phong cách cổng thanh toán SePay.
     - `template=standee`: Mẫu standee để bàn kèm thông tin ngân hàng thụ hưởng.
     - `template=qronly`: Mã QR tinh gọn 1:1 không kèm viền chân trang.
     - `template=compact`: Tinh gọn cho hóa đơn và màn hình nhỏ.

3. **Chèn Logo Tùy Chỉnh Ở Tâm (Center Logo)**:
   - **Huy hiệu Ngân hàng Tự động**: Tự nhận diện ngân hàng thụ hưởng và vẽ huy hiệu mang màu sắc nhận diện thương hiệu chính xác.
   - **Chữ tùy biến**: Huy hiệu mang nội dung ngắn (VD: `SEPAY`, `VIP`, `NAM`, `PAY`).
   - **Tải ảnh logo lên**: Hỗ trợ upload ảnh logo tùy biến (PNG, JPG, WebP), tự động co giãn và đệm viền. Luôn kiểm tra khả năng quét sau khi đổi logo, màu hoặc kích thước.

4. **Bộ Mã Hóa PNG Siêu Nhẹ (~4-6 KB)**:
   - Sử dụng bảng màu Indexed-Color Palette (`color_type = 3`, 16 màu, `PLTE` chunk 48 byte).
   - Bộ lọc quét dòng PNG Up Filter (`filter_type = 2`) triệt tiêu dung lượng các khối module liên tiếp.
   - Nén Zlib Level 9 (`Compression::best()`), dung lượng tùy thuộc nội dung và mẫu.
   - Chế độ Truecolor RGB tối ưu khi chèn ảnh logo nhiều màu (~8-12 KB).

5. **Deeplink Engine 33 App Ngân Hàng**:
   - Hỗ trợ Android `intent://` và iOS URL Scheme cho 33 app ngân hàng phổ biến nhất Việt Nam.
   - Có trang thanh toán dự phòng; không bảo đảm mở hoặc tự điền mọi ứng dụng.

6. **Web Studio Hiện Đại (Giao diện Sáng Sang Trọng)**:
   - Giao diện Web Studio nhúng trực tiếp vào binary, không cần cài đặt Node.js hay phụ thuộc static files bên ngoài.
   - Thiết kế nền sáng tối giản, hiện đại.
   - Xem trước realtime (debounce 200ms), tải ảnh PNG, sao chép payload EMVCo và copy link thanh toán nhanh chóng.

---

## 🛠️ Biên dịch từ mã nguồn

Dùng Rust stable và `Cargo.lock` của dự án. Riêng thư viện `image` 0.25.10 yêu cầu Rust từ 1.88; đây không phải cam kết về phiên bản Rust tối thiểu của toàn bộ dự án.

```bash
git clone https://github.com/ptn1411/vietqr-service.git
cd vietqr-service
cargo run --locked --release
```

Web Studio: `http://127.0.0.1:8090/`.

---

## 📡 RESTful API Documentation

### 1. `GET /img` (SePay Compatible Endpoint)
Dùng thông tin người nhận hợp lệ. Thiếu người nhận, ngân hàng không hỗ trợ, hoặc số tiền âm/sai định dạng sẽ bị từ chối. Chỉ bỏ qua số tiền hoặc truyền `0` nếu muốn QR để người chuyển tự nhập.

**Query Parameters:**
| Tham số | Kiểu | Mô tả |
| :--- | :--- | :--- |
| `bank` | string | Mã ngân hàng thụ hưởng (VD: `TPB`, `VCB`, `MB`, `TCB`...) |
| `acc` | string | Số tài khoản thụ hưởng |
| `template` | string | Mẫu giao diện: `ptn`, `sepay`, `standee`, `qronly`, `compact`, `halftone` |
| `badge` | string | Huy hiệu tâm: mã chữ tùy chọn, hoặc `none` để tắt hoàn toàn logo ở giữa |
| `dither` | string | *(Riêng `halftone`)* Thuật toán hạt: `floyd` (mặc định), `atkinson`, `bayer`, `threshold` |
| `colormode` | string | *(Riêng `halftone`)* Chế độ màu: `custom`, `bank` (theo màu ngân hàng), `photo` (đa sắc theo ảnh) |
| `fg` / `bg` | string | *(Riêng `halftone`)* Mã màu Hex cho hạt QR và nền giấy (VD: `fg=4c1d95&bg=faf5ff`) |
| `preset` | string | *(Riêng `halftone`)* Mã `preset_id` từ API nạp mẫu |
| `amount` | integer | Số tiền (VNĐ). Nếu bỏ qua tham số hoặc = 0, khách tự nhập khi quét |
| `des` | string | Nội dung chuyển khoản (tự chuẩn hóa an toàn) |
| `name` | string | Tên chủ tài khoản |

**Ví dụ chỉ để thử render, không chuyển tiền:**
```bash
curl "http://127.0.0.1:8090/img?bank=TPB&acc=0000000000&template=ptn&amount=50000&des=DEMO01&name=DEMO" -o qr_ptn.png
```

---

### 2. `GET /api/qr.png`
Tạo và xuất ảnh mã QR dạng PNG với khả năng tùy biến 2 dòng chân trang.

**Query Parameters:**
| Tham số | Kiểu | Mặc định | Mô tả |
| :--- | :--- | :--- | :--- |
| `bank` | string | Bắt buộc | Mã ngân hàng (VD: `TPB`, `VCB`, `MB`, `TCB`, `BIDV`...) |
| `acc` | string | Bắt buộc | Số tài khoản thụ hưởng |
| `amount` | integer | `0` | Số tiền (VNĐ). Nếu = 0, khách tự nhập khi quét |
| `memo` | string | rỗng | Nội dung chuyển khoản (tự khử dấu và ký tự lạ) |
| `name` | string | rỗng | Tên chủ tài khoản (tự chuyển in hoa không dấu) |
| `footer1` | string | rỗng | Dòng chữ chân trang 1 |
| `footer2` | string | rỗng | Dòng chữ chân trang 2 |
| `badge` | string | rỗng | Chữ huy hiệu tâm (nếu muốn ghi đè logo ngân hàng) |
| `scale` | integer | `8` | API nhận 1–16. Khi vẽ, QR đơn giới hạn 4–16 px/module, canvas 6–14; halftone dùng tỉ lệ riêng. |
| `square` | boolean | `false` | `true` để xuất hình vuông 1:1 không có footer |

---

### 3. `POST /api/qr.png` (Multipart Form Data)
Tạo mã QR hỗ trợ **upload logo tùy chỉnh** (PNG, JPG, WebP) đặt vào tâm QR.

---

### 4. `GET /api/pay`

Trả về JSON gồm chuỗi EMVCo, đường dẫn ảnh và link mở Web Hub nếu có mã ứng dụng phù hợp. Dùng cặp `bank` và `acc`, hoặc `ba=<tài khoản>@<ngân hàng>`. Các tham số `am`, `tn`, `bn` tương ứng với số tiền, nội dung, tên người nhận. Không ghép nhiều bộ thông tin người nhận khác nhau.

### 5. `GET /qr/pay`

Trang cho người mua xem thông tin thụ hưởng, sao chép chi tiết chuyển khoản, lưu ảnh QR hoặc mở ứng dụng ngân hàng. Khả năng mở và tự điền phải được kiểm tra trên từng thiết bị. Không diễn giải việc bấm nút hay mở ứng dụng là đã thanh toán.

### 6. Preset và phiên quản trị

- **Xuất**: `POST /api/halftone/preset` (multipart) nhận ảnh `halftone_img` cùng tùy chọn `dither`, `contrast`, `brightness`, `colormode`, `fg`, `bg`. JSON trả về **không tự lưu trên máy chủ**. Có thể render trực tiếp bằng trường `preset_json` của `POST /img` mà không cần lưu.
- **Đăng nhập**: `POST /api/admin/login`, JSON gồm `username` và `password`. Nếu chưa cấu hình thông tin quản trị hợp lệ, đăng nhập bị tắt. Token có hạn 15 phút. Không đặt token trong URL. Dùng `POST /api/admin/logout` với cùng token để đăng xuất.
- **Nạp mẫu**: gửi JSON tới `POST /api/halftone/import` với header `Authorization: Bearer <token>`. Dùng `preset_id` **trả về từ lần nạp** cho `GET /img?bank=TPB&acc=0000000000&template=halftone&preset=<preset_id>`. ID mẫu cũ có thể thay đổi khi nâng phiên bản.
- **Vòng đời**: mẫu chỉ ở RAM của từng tiến trình; không có lưu trữ bền hoặc đồng bộ nhiều máy. Tối đa 256 mẫu và 24 MiB dữ liệu lưới. Khi mất mẫu, nạp lại từ JSON gốc. Không dùng chung máy chủ mẫu cho các bên cần tách biệt dữ liệu.
- **Giới hạn**: toàn bộ yêu cầu tải lên tối đa 2 MiB. Ảnh Halftone tối đa 4096 px mỗi cạnh và 4.194.304 pixel tổng cộng.

---

## 🧪 Kiểm thử

```bash
cargo check --locked --all-targets
cargo test --locked
```

CI chạy kiểm thử trên Windows và Linux. Workflow đóng gói kiểm tra phiên bản trong `Cargo.toml` khớp tag đã tồn tại, chạy test trên hai nền tảng trước bước xuất bản và dùng Rust 1.92.0 cho bản phát hành. Không coi việc kiểm tra header PNG hoặc mở được URL là bằng chứng ứng dụng ngân hàng nhận đúng giao dịch. Trước khi dùng cho đơn hàng thật, hãy quét thử từng mẫu trên các thiết bị đích và kiểm tra ngân hàng, số tài khoản, số tiền cùng nội dung chuyển khoản.

Benchmark không chạy mặc định. Lệnh dưới đây đo xử lý nội bộ trong tiến trình, **không** đo thông lượng HTTP qua mạng, độ trễ thiết bị hay khả năng xử lý đồng thời của hệ thống triển khai.

```bash
cargo test --release --locked --test test_benchmark -- --ignored --nocapture
```

---

## 📄 Bản Quyền & Tác Giả

Dự án được xây dựng và phát triển bởi **Phạm Thành Nam**.
Mã nguồn phần mềm được phát hành theo giấy phép **MIT License**.

---

## ⚖️ Tuyên Bố Bản Quyền, Nhãn Hiệu & Miễn Trừ Trách Nhiệm (Legal Disclaimer)

1. **Chuẩn Kỹ Thuật & Quyền Tác Giả Phần Mềm**:
   - Thuật toán tạo chuỗi thanh toán tuân thủ quy chuẩn kỹ thuật tại **Quyết định số 1928/QĐ-NHNN ngày 05/10/2018** của Thống đốc Ngân hàng Nhà nước Việt Nam và đặc tả mở **EMVCo Merchant-Presented Mode (MPM)**.
   - Theo Điều 15 khoản 2 Luật Sở hữu trí tuệ Việt Nam, các văn bản quy chuẩn hành chính, nguyên lý, quy trình kỹ thuật không thuộc đối tượng bảo hộ quyền tác giả. Mã nguồn dịch vụ này được lập trình mới 100% bằng ngôn ngữ Rust (Clean-room implementation), hoàn toàn độc lập và không sao chép từ bất kỳ SDK đóng hay dịch vụ nội bộ nào.

2. **Nhãn Hiệu Thương Mại & Nhận Diện Logo**:
   - **VietQR** và **NAPAS 24/7** là các nhãn hiệu đã đăng ký thuộc quyền sở hữu của **Công ty Cổ phần Thanh toán Quốc gia Việt Nam (NAPAS)**.
   - Logo, tên gọi và bộ nhận diện thương hiệu của các ngân hàng thương mại (TPBank, Vietcombank, Techcombank, MBBank...) thuộc quyền sở hữu của các ngân hàng tương ứng.
   - Việc hiển thị huy hiệu, tên ngân hàng và logo VietQR/NAPAS trên mã QR và các ấn phẩm Standee là nhằm mục đích **chỉ dẫn khả năng tương thích thanh toán (Indicative Use / Fair Use)** theo hướng dẫn nhận diện thương hiệu VietQR của NAPAS, phục vụ người dùng quét mã thanh toán chính xác.
   - Dự án là một tiện ích công nghệ mã nguồn mở độc lập, **KHÔNG PHẢI** là dịch vụ chính thức, không đại diện và không có mối quan hệ liên kết hay ủy quyền tài chính với NAPAS, SePay hay Ngân hàng Nhà nước Việt Nam.

3. **Bảo Vệ Dữ Liệu Cá Nhân (Privacy by Design)**:
   - Ứng dụng xử lý mã QR trong bộ nhớ. URL có thể chứa thông tin người nhận, số tiền và nội dung giao dịch. Trình duyệt, hạ tầng mạng và reverse proxy có thể lưu những dữ liệu này; cấu hình logging riêng và tránh chia sẻ liên kết ngoài phạm vi cần thiết.

---
Nếu dự án giúp ích cho công việc nghiên cứu hoặc phòng thủ của bạn, bạn có thể ủng hộ để duy trì tài liệu, test và các workflow mới. Mọi khoản đóng góp đều hoàn toàn tự nguyện.

- Ngân hàng: **TPBank**
- Chủ tài khoản: **PHAM THANH NAM**
- Số tài khoản: **69238686888**

<p align="center">
  <img src="https://raw.githubusercontent.com/ptn1411/skill/main/qr-sepay.png" alt="QR SePay TPBank" width="300">
</p>
