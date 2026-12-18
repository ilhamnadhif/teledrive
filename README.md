# TeleDrive untuk Mac

Klien macOS Apple Silicon untuk membaca channel yang sudah dipakai [TeleDrive](https://github.com/Mahmud0808/TeleDrive/tree/5126d7d). Core Rust memakai TDLib, Tauri 2, WebKit, dan cache SQLite. Versi 0.1.0 ini masih perlu diverifikasi dengan akun dan koleksi Telegram yang sebenarnya.

## Menjalankan

Gunakan macOS 13+ Apple Silicon dengan Command Line Tools, Rust dan Node.js. Untuk pengembangan, jalankan `npm ci` lalu `npm run dev`. Untuk membuat paket lokal tanpa kunci rilis, jalankan `npm run build:local`. Hasilnya berada di `src-tauri/target/release/bundle/macos/TeleDrive.app`. Build lokal menggunakan tanda tangan ad hoc tanpa notarisasi Apple. TDLib diambil dari dependensi npm yang dikunci di package-lock.json. FFmpeg di /opt/homebrew/bin atau /usr/local/bin diperlukan untuk konversi media opsional dan beberapa thumbnail video.

1. Masukkan API ID dan hash aplikasi dari my.telegram.org langsung di jendela TeleDrive. Pilih login telepon atau QR. Jika Telegram memerlukan kode, sandi dua langkah, atau verifikasi email, masukkan langsung di aplikasi.
2. Pilih **channel privat lama** berdasarkan nama dan ID. Daftar bisa memuat channel lain. Pemindaian membaca riwayat, manifest, indeks folder, dan cadangan kunci. Pemulihan enkripsi memerlukan passphrase yang cocok. Periksa jumlah file, item terkunci dan bagian tidak lengkap. Membaca file lama tidak memerlukan upload ulang.
3. Bandingkan beberapa nama, folder, dan hash unduhan dengan aplikasi lama. Lakukan uji tulis pertama di channel uji yang terpisah. Setelah perubahan di perangkat lain, pilih profil → Sync now sebelum mengedit. Saat login berikutnya aplikasi membuka indeks lokal terakhir.
4. Upload baru dan perubahan caption melalui menu file memerlukan konfirmasi awal per sesi. Favorit, pindah, nama, arsip, sembunyikan, dan sampah mengubah metadata Telegram. Perubahan bersamaan dari perangkat lain bisa tertimpa. Dokumen impor tanpa manifest tidak diedit. Folder baru disimpan lokal hingga upload pertama membawa path-nya. Aplikasi tidak menimpa dokumen indeks folder milik klien lain.
5. Transfers menampilkan antrean, progress, dan kegagalan. Transfer yang belum selesai kembali sebagai paused setelah restart. Jeda dan pembatalan upload berlaku antarbagian. Bagian yang sudah diterima Telegram tetap ada. Pembatalan bukan perintah untuk menghapus pesan. Download dilanjutkan melalui cache ketika tersedia.
6. Backups mendukung pemindaian manual, per jam, harian atau mingguan saat aplikasi terbuka di drive tersebut. Penjadwalan aktif hanya setelah dipilih. File tersembunyi yang diawali titik dan symlink dalam folder dilewati. File yang kontennya berubah disimpan sebagai versi baru. Saat koneksi terputus di tengah pengiriman, sinkronkan dahulu sebelum retry untuk mengecek apakah Telegram sudah menerima pesan.

## Pratinjau dan data lokal

- Klik atau tekan spasi pada kartu. Gunakan tombol panah untuk berpindah, ⌘K untuk mencari dan ⌘J untuk membuka antrean. Halaman awal membatasi jumlah kartu yang dirender. Gunakan Show more atau cari di seluruh daftar.
- Pemutar WebKit menerima byte range dengan batas 4 MiB per respons video/audio. Ketersediaan streaming dan seek bergantung pada codec dan kontainer. Gambar HEIC memakai sips dengan dimensi asli untuk preview. Gambar dan PDF dapat membutuhkan keseluruhan file. Untuk file yang tidak didukung, Quick Look dan konversi FFmpeg membuat salinan sementara penuh. Download menyimpan file asli. Tidak semua format punya penampil.
- Pengaturan awal cache preview adalah 5 GiB dan 7 hari sejak akses terakhir. Thumbnail dibatasi terpisah sampai 500 MiB. Pembersihan dijalankan berkala, manual, atau saat keluar jika dipilih. Angka ukuran cache melaporkan payload aktif. Halaman database SQLite yang siap dipakai ulang, staging TDLib, dan file sementara decoder dapat membutuhkan ruang tambahan.
- Session, database TDLib, indeks, cache dan antrean berada di `~/Library/Application Support/id.ilham.teledrive.mac/`. Perubahan paket .app mempertahankan folder ini. Telegram tetap bisa mencabut sesi. Jangan menghapus atau membagikan folder tersebut. Kunci perangkat berada di file lokal mode 0600 dalam direktori 0700. Salinan lengkap direktori itu dapat dipakai membuka data. Staging TDLib dan file kerja Quick Look tidak mendapat lapisan enkripsi cache. Gunakan FileVault.
- Folder `dist` hanya memuat antarmuka native. [Prototipe browser](PROTOTYPE.md) dan [fixture 10.000 file](qa.html) memakai data simulasi. Fixture tidak dikemas. Untuk melihat keduanya gunakan server HTTP lokal dengan alamat bind 127.0.0.1.

## Pembaruan privat

Profil → Check for updates memeriksa rilis stabil bertag `vX.Y.Z` dari ilhamnadhif/teledrive melalui GitHub CLI. Gunakan `gh auth login` untuk akun dengan akses repo. Aplikasi tidak menyimpan token GitHub. Paket yang diunduh diverifikasi dengan kunci publik Minisign yang disematkan, lalu versi, identifier dan signature macOS diperiksa. Versi sebelumnya disimpan di samping .app. Keluar dan buka kembali aplikasi setelah pemasangan.

Untuk pengelola, samakan versi Cargo.toml dan tauri.conf.json, jalankan `npm run release` dan uji paket. Simpan kunci lokal `~/.tauri/teledrive-mac.key` dengan aman di luar Git dan cadangkan secara terenkripsi. Jangan ganti kunci tanpa rencana rotasi. Rilis privat membutuhkan dua aset yang dihasilkan di direktori bundle/macos, yaitu `TeleDrive.app.tar.gz` dan `TeleDrive.app.tar.gz.sig`. Konfigurasi lokal menggunakan pengecualian validasi pustaka karena ad hoc tidak memiliki Apple Team ID. Sebelum distribusi publik, gunakan identitas Developer ID untuk aplikasi dan TDLib, hapus pengecualian, lalu lakukan notarisasi.

## Verifikasi

- `npm test` memeriksa JS, format Rust, Clippy, tes Rust dan alur integrasi menggunakan transport Telegram tiruan serta TDLib asli tanpa login.
- Setelah build rilis, jalankan `cd src-tauri && cargo test --locked -- --ignored --test-threads=1` untuk peluncuran native dengan data terisolasi, pengecekan repo aktual, serta instalasi paket bertanda tangan dan pengujian manipulasi arsip di lokasi sementara.
- `cd src-tauri && cargo test --release ten_thousand_files -- --nocapture` mengukur konstruksi dan serialisasi metadata sintetis. Angka ini tidak mengukur jaringan atau rendering.
- Uji live yang masih diperlukan mencakup login Telegram, perbandingan file dari versi lama, round-trip channel terpisah, seek video besar, gangguan jaringan dan upgrade dari rilis sebelumnya dengan sesi aktif.
