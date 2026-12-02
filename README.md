# OpenWhispr

Ứng dụng đọc chính tả tiếng Việt dành cho Windows 10/11 x64, viết bằng Rust với giao diện sáng. Cửa sổ nổi nằm trên các cửa sổ khác và có thể kéo đến vị trí thuận tiện.

- **Thu âm** bằng nút trên cửa sổ nổi hoặc phím tắt toàn cục `Ctrl+Shift+Space`. Trong **Cài đặt → Phím tắt**, nhấp vào tổ hợp hiện tại hoặc **Thêm tổ hợp** và nhấn các phím muốn dùng. Chọn chế độ nhấn bật/tắt hoặc giữ để nói.
- **Mở cài đặt** từ biểu tượng OpenWhispr ở khay hệ thống hoặc bằng cách nhấp phải vào biểu tượng nổi. Trang **Chung** có vị trí biểu tượng, tự ẩn, âm báo, khởi động khi đăng nhập và lựa chọn micrô.
- **Nhận dạng tiếng nói** qua máy chủ tự lưu trữ. Mặc định ứng dụng dùng `https://stt.gehihi.dev/v1` và mô hình `vietasr`. Bạn có thể đổi máy chủ, mô hình, micrô và thêm tiêu đề HTTP, chẳng hạn `Authorization` hoặc `X-API-Key`.
- **Truyền trực tiếp** qua VietASR khi bật trong **Cài đặt**. Máy chủ nhận PCM16 mono 16 kHz qua WebSocket. Bản xem trước có thể thay đổi trong lúc nói. Khi kết thúc, ứng dụng dùng kết quả cuối của máy chủ. Nếu stream lỗi, ứng dụng gửi bản ghi WAV tới cùng máy chủ qua HTTP.
- **Bộ nhớ tạm** có hai lựa chọn riêng, cùng bật theo mặc định. **Tự động dán** chèn bản chép lời vào ô nhập đang dùng. **Giữ bản chép lời trong bộ nhớ tạm** lưu kết quả để dán lại bằng Ctrl + V. Khi chỉ bật tự động dán, OpenWhispr khôi phục bộ nhớ tạm sau khi dán và tôn trọng nội dung mới bạn sao chép.

Giới hạn một bản ghi là 10 phút. Dữ liệu âm thanh nằm trong bộ nhớ và được gửi tới máy chủ đang cấu hình. Địa chỉ, mô hình, phím tắt và tiêu đề HTTP được lưu trong tệp `OpenWhispr Rust/cai-dat.json` thuộc thư mục cấu hình của người dùng. Giá trị các tiêu đề HTTP trong tệp này là văn bản thuần. Nếu đang dùng bản Electron, nhập lại các tùy chọn muốn giữ trong **Cài đặt**.

## Cài đặt và biên dịch

Tải gói `OpenWhispr-Windows-x64` từ lần chạy GitHub Actions thành công, giải nén rồi mở `OpenWhispr-CaiDat.exe`. Giữ tùy chọn **Mở OpenWhispr** trên màn hình cuối để chạy ngay. Bạn cũng có thể mở **OpenWhispr** từ menu Start. [GitHub Actions](https://github.com/longkunz/openwhispr/actions/workflows/rust.yml)

Để biên dịch trên Windows x64, cài Rust 1.88 trở lên với bộ công cụ MSVC và NSIS 3. Chạy `cargo run --locked` khi phát triển hoặc tạo bộ cài bằng các lệnh sau.

```powershell
cargo build --locked --release
makensis packaging/windows.nsi
```

## Kiểm thử

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Rust Anything 5.1.0 được dùng để phân tích bản Electron và đối chiếu URL WebSocket của bản Rust với hàm gốc. Các bài kiểm thử Rust dùng máy chủ cục bộ để kiểm tra thứ tự PCM/EOF, bản xem trước thay đổi, kết quả rỗng và gửi WAV khi mất stream. Giao thức nguồn được mô tả trong [VietASR v0.1.0](https://github.com/dangvansam/viet-asr/blob/v0.1.0/server/README.md#streaming--websocket).

## Giấy phép

[MIT](LICENSE). Phông Noto Sans được nhúng với giấy phép [SIL OFL 1.1](assets/NotoSans-LICENSE.txt).

Logo, biểu tượng Windows, dấu vòng âm thanh và icon điều hướng dùng tài nguyên từ bản Electron của OpenWhispr. [Mã nguồn gốc](https://github.com/longkunz/openwhispr/tree/222655bb7c10a8043c1a6ea812e4fd4b9fefa3bb/src)
