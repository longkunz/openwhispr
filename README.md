# OpenWhispr

Ứng dụng đọc chính tả tiếng Việt dành cho Windows 10/11 x64, viết bằng Rust với giao diện sáng. Cửa sổ nổi nằm trên các cửa sổ khác và có thể kéo đến vị trí thuận tiện.

- **Thu âm** bằng nút trên cửa sổ nổi hoặc phím tắt toàn cục `Ctrl+Shift+Space`. Trong **Cài đặt → Phím tắt**, nhấp vào tổ hợp hiện tại hoặc **Thêm tổ hợp** và nhấn các phím muốn dùng. Chọn chế độ nhấn bật/tắt hoặc giữ để nói.
- **Mở cài đặt** từ biểu tượng OpenWhispr ở khay hệ thống hoặc bằng cách nhấp phải vào biểu tượng nổi. Trang **Chung** có vị trí biểu tượng, tự ẩn, âm báo, khởi động khi đăng nhập và lựa chọn micrô.
- **Nhận dạng tiếng nói** qua máy chủ tự lưu trữ. Mặc định ứng dụng dùng `https://stt.gehihi.dev/v1` và mô hình `vietasr`. Bạn có thể đổi máy chủ, mô hình, micrô và thêm tiêu đề HTTP, chẳng hạn `Authorization` hoặc `X-API-Key`.
- **Truyền trực tiếp** qua VietASR khi bật trong **Cài đặt**. Máy chủ nhận PCM16 mono 16 kHz qua WebSocket. Bản xem trước có thể thay đổi trong lúc nói. Khi kết thúc, ứng dụng dùng kết quả cuối của máy chủ. Nếu stream lỗi, ứng dụng gửi bản ghi WAV tới cùng máy chủ qua HTTP.
- **Bộ nhớ tạm** có hai lựa chọn riêng, cùng bật theo mặc định. **Tự động dán** chèn bản chép lời vào ô nhập đang dùng. **Giữ bản chép lời trong bộ nhớ tạm** lưu kết quả để dán lại bằng Ctrl + V. Khi chỉ bật tự động dán, OpenWhispr khôi phục bộ nhớ tạm sau khi dán và tôn trọng nội dung mới bạn sao chép.

Giới hạn một bản ghi là 10 phút. Dữ liệu âm thanh nằm trong bộ nhớ và được gửi tới máy chủ đang cấu hình. Địa chỉ, mô hình, phím tắt và tiêu đề HTTP được lưu trong tệp `OpenWhispr Rust/cai-dat.json` thuộc thư mục cấu hình của người dùng. Giá trị các tiêu đề HTTP trong tệp này là văn bản thuần. Nếu đang dùng bản Electron, nhập lại các tùy chọn muốn giữ trong **Cài đặt**.

## Cài đặt và biên dịch

### Tải bản dựng sẵn

Tải gói `OpenWhispr-Windows-x64` từ lần chạy [GitHub Actions](https://github.com/longkunz/openwhispr/actions/workflows/rust.yml) thành công, giải nén rồi mở `OpenWhispr-CaiDat.exe`. Giữ tùy chọn **Mở OpenWhispr** trên màn hình cuối để chạy ngay. Bạn cũng có thể mở **OpenWhispr** từ menu Start.

### Yêu cầu môi trường (Windows 10/11 x64)

- **Rust 1.88 trở lên** (`rustup` / `cargo`) kèm **MSVC Build Tools** (Desktop development with C++ trong Visual Studio hoặc Visual Studio Build Tools).
- **NSIS 3** (chỉ cần khi đóng gói bộ cài `OpenWhispr-CaiDat.exe`).

Cài nhanh Rust và NSIS bằng `winget`:

```powershell
winget install --id Rustlang.Rustup -e
winget install --id NSIS.NSIS -e
```

Sau khi cài, mở lại PowerShell để cập nhật `PATH` (hoặc đảm bảo `PATH` có `%USERPROFILE%\.cargo\bin` và `C:\Program Files (x86)\NSIS`).

### Chạy phát triển và build `.exe`

- Chạy trực tiếp ở chế độ phát triển:

```powershell
cargo run --locked
```

- Build file chạy release (`target\release\openwhispr.exe`):

```powershell
cargo build --locked --release
```

- Đóng gói bộ cài Windows (`OpenWhispr-CaiDat.exe`):

```powershell
& "${env:ProgramFiles(x86)}\NSIS\makensis.exe" packaging/windows.nsi
```

*(Có thể gọi `makensis packaging/windows.nsi` nếu thư mục cài NSIS đã nằm trong `PATH`.)*

Đầu ra sau khi build:
- `target\release\openwhispr.exe`: Bản chạy trực tiếp (portable).
- `OpenWhispr-CaiDat.exe`: Bộ cài đặt Windows (NSIS).

## Kiểm thử

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Để chạy thêm bài kiểm thử tự dán vào ô nhập trình duyệt trên Windows:

```powershell
$env:OPENWHISPR_TEST_BROWSER = "1"
cargo test --locked
```

Rust Anything 5.1.0 được dùng để phân tích bản Electron và đối chiếu URL WebSocket của bản Rust với hàm gốc. Các bài kiểm thử Rust dùng máy chủ cục bộ để kiểm tra thứ tự PCM/EOF, bản xem trước thay đổi, kết quả rỗng và gửi WAV khi mất stream. Giao thức nguồn được mô tả trong [VietASR v0.1.0](https://github.com/dangvansam/viet-asr/blob/v0.1.0/server/README.md#streaming--websocket).

## Giấy phép

[MIT](LICENSE). Phông Noto Sans được nhúng với giấy phép [SIL OFL 1.1](assets/NotoSans-LICENSE.txt).

Logo, biểu tượng Windows, dấu vòng âm thanh và icon điều hướng dùng tài nguyên từ bản Electron của OpenWhispr. [Mã nguồn gốc](https://github.com/longkunz/openwhispr/tree/222655bb7c10a8043c1a6ea812e4fd4b9fefa3bb/src)
