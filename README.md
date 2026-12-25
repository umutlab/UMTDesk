<p align="center"><img src="assets/icon.png" width="112" alt=""></p>
<h1 align="center">UMTDesk</h1>
<p align="center">Windows için hafif duvar kâğıdı, fare imleci ve masaüstü karı.<br>Wallpapers, mouse cursors and desktop snow for Windows in one light app.</p>
<p align="center"><a href="https://github.com/umutlab/UMTDesk/releases/latest"><b>İndir · Download</b></a> · <a href="#english">English</a></p>

![Kar sekmesi](.github/images/snow.png)

## Neler yapar?

- **Duvar kâğıdı:** Kendi fotoğrafını, GIF'ini ya da MP4 videonu masaüstüne koyar. Her ekrana ayrı seçebilirsin.
- **Keşfet:** Oyun, anime, doğa, uzay, araba ve yılbaşı kategorilerinde internetten duvar kâğıdı bulur.
- **Fare imleci:** `.cur`, `.ani` ya da `.png` dosyanı imleç yapar. Eski imleçlerin saklanır, tek tıkla geri gelir.
- **Kar:** Kışın masaüstüne kar yağar ve görev çubuğunun üstünde birikir. Kara basılı tutup sürükleyince kartopu olur. Topları üst üste koyunca kardan adam olur.

## Kurulum

[Son sürümden](https://github.com/umutlab/UMTDesk/releases/latest) `UMTDesk.exe` dosyasını indirip aç. Kurulum ve yönetici izni gerekmez. Windows 10 ve 11'de (64 bit) çalışır.

Program imzalı olmadığı için Windows ilk açılışta uyarı gösterebilir. Dosyayı `SHA256SUMS.txt` ile doğrulayabilirsin.

UMTwallpaper kullanıyorsan ayarların ilk açılışta kendiliğinden gelir.

## Bilgisayarı yorar mı?

Masaüstünü bir program ya da oyun kapladığında kar ve videolar durur. Ayar penceresini kapatınca yalnızca küçük bir arka plan işlemi kalır.

@@OLCUM_TR@@

## Gizlilik

İnternete yalnızca Keşfet sayfası bağlanır: fotoğraflar için wallhaven.cc, hareketli duvar kâğıtları için GitHub. Hesap, reklam ve izleme yoktur. Fotoğrafların hakları sahiplerinindir; her birinin kaynağı programda açılabilir.

---

<h2 id="english">English</h2>

- **Wallpaper:** use your own photo, GIF or MP4, with a different one on each screen.
- **Discover:** find wallpapers online by category: gaming, anime, nature, space, cars and Christmas.
- **Mouse cursor:** turn a `.cur`, `.ani` or `.png` file into your cursor. Your old cursors are kept and come back with one click.
- **Snow:** in winter it snows on your desktop and piles up on the taskbar. Hold and drag the snow to make a snowball, and stack balls to build a snowman.

Download `UMTDesk.exe` from the [latest release](https://github.com/umutlab/UMTDesk/releases/latest) and open it. There is nothing to install and no administrator rights are needed. It runs on 64-bit Windows 10 and 11. The program is not signed, so Windows may show a warning the first time; `SHA256SUMS.txt` lets you check the file.

Snow and videos stop while a program or a game covers the desktop.

@@OLCUM_EN@@

Only the Discover page uses the internet: wallhaven.cc for photos and GitHub for moving wallpapers. There are no accounts, ads or tracking. Photos belong to their owners, and the app links to the source of each one.

### Build

```powershell
cargo build --release
```

Needs Rust 1.92 or newer with the MSVC toolchain. The moving wallpapers and the snow pictures were made for this project.

## Lisans · License

[MIT](LICENSE)
