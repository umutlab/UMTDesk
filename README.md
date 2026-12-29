<p align="center"><img src="assets/icon.png" width="112" alt=""></p>
<h1 align="center">UMTDesk</h1>
<p align="center">Windows için hafif duvar kâğıdı, fare imleci ve masaüstü karı.<br>Wallpapers, mouse cursors and desktop snow for Windows in one light app.</p>
<p align="center"><a href="https://github.com/umutlab/UMTDesk/releases/latest"><b>İndir · Download</b></a> · <a href="#english">English</a></p>

![Kar sekmesi](.github/images/snow.png)

## Neler yapar?

- **Duvar kâğıdı:** Kendi fotoğrafını, GIF'ini ya da MP4 videonu masaüstüne koyar. Her ekrana ayrı seçebilirsin.
- **Keşfet:** Oyun, anime, doğa, uzay, araba ve yılbaşı kategorilerinde internetten duvar kâğıdı bulur.
- **Fare imleci:** `.cur`, `.ani` ya da `.png` dosyanı imleç yapar. Eski imleçlerin saklanır, tek tıkla geri gelir.
- **Kar:** Kışın masaüstüne kar yağar. Görev çubuğunda, pencerelerin üstünde ve yazı yazdığın kutunun kenarında birikir.
  - Kara basılı tutup sürükleyince kartopu olur. Yüksekten bırakırsan yere çarpınca dağılır.
  - İki topu üst üste koyunca kardan adam olur, üçüncüsüyle atkı takar. Başı fare imlecini izler.
  - Pencereyi taşıyınca kar onunla gelir, hızlı sallayınca ya da kapatınca dökülür.

## Kurulum

[Son sürümden](https://github.com/umutlab/UMTDesk/releases/latest) `UMTDesk-Setup.exe` dosyasını indirip aç. Yönetici izni gerekmez. Yeni sürümü eskisinin üstüne kurabilirsin; ayarların kalır. Kaldırınca eski fare imleçlerin geri gelir. Kurmadan kullanmak istersen `UMTDesk.exe` tek başına da çalışır (64 bit).

Program imzalı olmadığı için Windows ilk açılışta uyarı gösterebilir. Dosyayı `SHA256SUMS.txt` ile doğrulayabilirsin.

UMTwallpaper kullanıyorsan ayarların ilk açılışta kendiliğinden gelir.

### Eski bilgisayarlar

Windows 10 ya da 11 gerekir; Windows 7 ve 8'de çalışmaz. Kurulum programı 32 ve 64 bit Windows için doğru sürümü kendi seçer.

- **Ekran kartı sürücüsü:** Ayar penceresi OpenGL 2.0, duvar kâğıdı Direct3D 11 video desteği ister. Windows'un "Temel Görüntü Bağdaştırıcısı" yetmez; kartın kendi sürücüsünü kur.
- **Windows N:** Videolar için Microsoft'un Medya Özellik Paketi gerekir. Diğer her şey onsuz çalışır.
- **Yavaş bilgisayar:** Video yerine fotoğraf seç, videoyu 30 FPS ile sınırla ve Kar sayfasından karı kapat.

## Bilgisayarı yorar mı?

Tam ekran oyun ya da film açılınca o ekranda kar durur. Masaüstü tamamen örtülünce videolar da durur. Ayar penceresini kapatınca yalnızca küçük bir arka plan işlemi kalır.

Kar iki ekrana yağarken bir işlemci çekirdeğinin yaklaşık %5–8'ini ve 20–25 MB bellek kullanır (12 iş parçacıklı bir bilgisayarda ölçüldü). Kar kapalıyken arka plan işlemi %0 işlemci ve 2 MB bellek kullanır.

## Gizlilik

İnternete yalnızca Keşfet sayfası bağlanır: fotoğraflar için wallhaven.cc, hareketli duvar kâğıtları için GitHub. Hesap, reklam ve izleme yoktur. Karın yazı kutusuna düşmesi için Windows'tan yalnızca kutunun türü ve yeri sorulur; yazdıkların okunmaz. Bunu Kar sayfasından kapatabilirsin. Fotoğrafların hakları sahiplerinindir; her birinin kaynağı programda açılabilir.

---

<h2 id="english">English</h2>

- **Wallpaper:** use your own photo, GIF or MP4, with a different one on each screen.
- **Discover:** find wallpapers online by category: gaming, anime, nature, space, cars and Christmas.
- **Mouse cursor:** turn a `.cur`, `.ani` or `.png` file into your cursor. Your old cursors are kept and come back with one click.
- **Snow:** in winter it snows on your desktop. Snow settles on the taskbar, on top of windows and on the box you are typing in. Hold and drag it to make a snowball; dropped from high up, it bursts. Two stacked balls make a snowman and a third adds a scarf. Its head follows your pointer.

Download `UMTDesk-Setup.exe` from the [latest release](https://github.com/umutlab/UMTDesk/releases/latest) and open it. No administrator rights are needed. A new version installs over the old one and keeps your settings; uninstalling gives your old cursors back. `UMTDesk.exe` also runs on its own without installing (64-bit). The program is not signed, so Windows may show a warning the first time; `SHA256SUMS.txt` lets you check the file.

**Older PCs:** Windows 10 or 11 is needed, not 7 or 8. Setup picks the 32-bit or 64-bit version for you. The settings window needs OpenGL 2.0 and wallpapers need Direct3D 11 video support, so install the graphics card's own driver; Windows' "Basic Display Adapter" is not enough. Windows N needs the Media Feature Pack for videos only. On a slow PC, use a photo instead of a video, limit videos to 30 FPS and turn the snow off.

Snow stops on a screen that shows a full-screen game or film, and videos stop while the desktop is covered.

While it snows on two screens, the app uses about 5–8% of one processor core and 20–25 MB of memory (measured on a PC with 12 threads). With snow off, the background process uses 0% and 2 MB.

Only the Discover page uses the internet: wallhaven.cc for photos and GitHub for moving wallpapers. There are no accounts, ads or tracking. To let snow settle on a text box, the app asks Windows only what kind of box it is and where, never what is in it. You can turn this off on the Snow page. Photos belong to their owners, and the app links to the source of each one.

### Build

```powershell
rustup target add x86_64-pc-windows-msvc i686-pc-windows-msvc
cargo build --release --target x86_64-pc-windows-msvc --target i686-pc-windows-msvc
iscc installer\UMTDesk.iss
```

Needs Rust 1.92 or newer with the MSVC toolchain, and [Inno Setup 6](https://jrsoftware.org/isinfo.php) for `dist\UMTDesk-Setup.exe`. The moving wallpapers and the snow pictures were made for this project.

## Lisans · License

[MIT](LICENSE)
