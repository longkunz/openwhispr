# OpenWhispr

Ứng dụng đọc chính tả tiếng Việt viết bằng Rust, với giao diện sáng. Cửa sổ nổi nằm trên các cửa sổ khác và có thể kéo đến vị trí thuận tiện.

- **Thu âm** bằng nút trên cửa sổ nổi hoặc phím tắt toàn cục `Ctrl+Shift+Space`. Trong phần **Cài đặt**, bạn có thể đổi tổ hợp phím hoặc bật chế độ giữ phím để nói.
- **Nhận dạng tiếng nói** qua máy chủ tự lưu trữ. Mặc định ứng dụng dùng `https://stt.gehihi.dev/v1` và mô hình `vietasr`. Bạn có thể đổi máy chủ, mô hình, micrô và thêm tiêu đề HTTP, chẳng hạn `Authorization` hoặc `X-API-Key`.
- **Truyền trực tiếp** qua VietASR khi bật trong **Cài đặt**. Máy chủ nhận PCM16 mono 16 kHz qua WebSocket. Bản xem trước có thể thay đổi trong lúc nói. Khi kết thúc, ứng dụng dùng kết quả cuối của máy chủ. Nếu stream lỗi, ứng dụng gửi bản ghi WAV tới cùng máy chủ qua HTTP.
- **Sao chép và dán** kết quả cuối. Ứng dụng sao chép kết quả vào bộ nhớ tạm. Nếu bật tự dán, hãy dùng phím tắt khi con trỏ đang ở nơi cần nhập văn bản.

Giới hạn một bản ghi là 10 phút. Dữ liệu âm thanh nằm trong bộ nhớ và được gửi tới máy chủ đang cấu hình. Địa chỉ, mô hình, phím tắt và tiêu đề HTTP được lưu trong tệp `OpenWhispr Rust/cai-dat.json` thuộc thư mục cấu hình của người dùng. Giá trị các tiêu đề HTTP trong tệp này là văn bản thuần. Nếu đang dùng bản Electron, nhập lại các tùy chọn muốn giữ trong **Cài đặt**.

## Cài đặt và biên dịch

Cần Rust 1.88 trở lên. Có thể chạy `cargo run --locked` khi phát triển.

| Hệ điều hành | Đóng gói |
| --- | --- |
| Windows | Chạy `cargo build --locked --release` rồi chạy `makensis packaging/windows.nsi` với NSIS 3. Bộ cài tiếng Việt xuất ra `OpenWhispr-CaiDat.exe` và cài cho người dùng hiện tại. |
| Debian / Ubuntu | Cài `build-essential`, `pkg-config`, `libasound2-dev` và `libxkbcommon-dev`, rồi chạy `./packaging/linux.sh`. Cài tệp trong `dist/` bằng `sudo apt install ./dist/<tên-tệp>.deb`. Cần phiên X11 hoặc XWayland. Phím tắt toàn cục và tự dán trên Linux nhắm tới ứng dụng X11. |
| macOS | Chạy `./packaging/macos.sh` trên máy Mac có Xcode Command Line Tools. Mở `OpenWhispr.app` từ gói ZIP trong `dist/` và cấp quyền micrô. Tự dán cần thêm quyền Trợ năng của macOS. |

## Kiểm thử

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Rust Anything 5.1.0 được dùng để phân tích bản Electron và đối chiếu URL WebSocket của bản Rust với hàm gốc. Các bài kiểm thử Rust dùng máy chủ cục bộ để kiểm tra thứ tự PCM/EOF, bản xem trước thay đổi, kết quả rỗng và gửi WAV khi mất stream. Giao thức nguồn được mô tả trong [VietASR v0.1.0](https://github.com/dangvansam/viet-asr/blob/v0.1.0/server/README.md#streaming--websocket).

## Giấy phép

[MIT](LICENSE). Phông Noto Sans được nhúng với giấy phép [SIL OFL 1.1](assets/NotoSans-LICENSE.txt).
