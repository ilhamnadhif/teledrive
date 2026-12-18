# TeleDrive · Prototipe macOS

Jalankan dari root proyek dengan `python3 -m http.server 4173 --bind 127.0.0.1`, lalu buka [prototipe](http://127.0.0.1:4173/design/). Gunakan HTTP lokal agar browser dapat memuat modul HEIC dan berkas contoh.

Klik kartu file untuk membuka pratinjau. Gunakan panah kiri dan kanan untuk berpindah, Esc untuk menutup, dan ⌘K untuk mencari. Saat kartu mendapat fokus melalui Tab, spasi membuka pratinjau. Menu titik tiga berisi aksi file. Upload dan drag-and-drop menerima berkas lokal tanpa filter ekstensi. Memuat ulang halaman menghapus perubahan sesi. Tidak ada login, sinkronisasi, atau operasi terhadap akun Telegram.

HEIC didekode di browser untuk pratinjau. Download tetap menggunakan file sumber. Video, audio dan PDF bergantung pada kemampuan browser. Format tanpa penampil mendapat keterangan dan opsi unduh. Contoh MP4 berupa klip gerakan kamera dari foto. Gelombang audio bersifat ilustratif.

## Uji scroll otomatis

Setelah menjalankan `npm ci` dan `npm run prepare-ui`, buka [halaman uji](http://127.0.0.1:4173/design/qa.html) dari server lokal di atas. Jalankan `await checkPagination()` di konsol halaman. Pengujian menggunakan data contoh untuk memeriksa pemuatan otomatis file dan folder, posisi scroll, pemilihan file, pencarian, navigasi folder, dan galeri. Jalankan `await checkFullScroll()` untuk menelusuri semua 10.000 file contoh hingga akhir.

## Catatan kompatibilitas untuk tahap Rust

Acuan [Mahmud0808/TeleDrive, revisi 5126d7d](https://github.com/Mahmud0808/TeleDrive/tree/5126d7d). Belum ada pengujian dengan channel pengguna. Versi yang digunakan saat mengunggah perlu dicocokkan dengan contoh data lama.

1. Masuk melalui TDLib dengan akun yang punya akses ke channel lama. Pilih channel berdasarkan chat ID dan mulai dalam mode baca saja. Hindari pembuatan channel baru, penggantian caption, atau publikasi indeks otomatis saat pemindaian.
2. Baca [ManifestCodec](https://github.com/Mahmud0808/TeleDrive/blob/5126d7d/shared/src/jvmCommonMain/kotlin/com/drdisagree/teledrive/data/remote/telegram/ManifestCodec.kt) dan [RemoteFileManifest](https://github.com/Mahmud0808/TeleDrive/blob/5126d7d/shared/src/commonMain/kotlin/com/drdisagree/teledrive/data/remote/telegram/RemoteFileManifest.kt). Caption td1: berisi JSON. tde1: menggunakan kunci bersama dan tdk1: memakai kunci drive. Untuk yang terkunci, pulihkan kunci dari cadangan dengan frasa pemulihan yang sesuai jika tersedia. Jangan menganggap file terkunci sebagai dokumen tanpa metadata.
3. Gabungkan dengan [RemoteFolderState](https://github.com/Mahmud0808/TeleDrive/blob/5126d7d/shared/src/commonMain/kotlin/com/drdisagree/teledrive/data/remote/telegram/RemoteFolderState.kt) dari teledrive.folders.json dengan penanda #teledrive-folders. Pertahankan ID folder, folder kosong, status hapus, dan atribut yang belum dikenali. Pisahkan dokumen internal dari file pengguna.
4. Ikuti [SyncRepositoryImpl](https://github.com/Mahmud0808/TeleDrive/blob/5126d7d/shared/src/jvmCommonMain/kotlin/com/drdisagree/teledrive/data/repository/SyncRepositoryImpl.kt). Kelompokkan bagian v2 per drive dan ID file dengan pc, pi, po, ps. Tandai bagian hilang, periksa ukuran dan hash bila tersedia. Pertahankan lokasi pesan untuk tiap bagian. Uji dua file berbeda dengan isi identik.
5. Bandingkan folder, jumlah file, favorit, sampah, dan hasil unduhan dengan aplikasi lama. Uji tulis dan baca dua arah di channel uji terpisah sebelum mengaktifkan penulisan di drive lama. Unggah sebagai dokumen asli dan buat turunan pratinjau secara lokal. Untuk macOS, evaluasi Image I/O untuk HEIC, AVFoundation untuk media dan Quick Look untuk dokumen, dengan opsi decoder tambahan jika dibutuhkan.

## Aset

Foto contoh dari Unsplash tercantum di [photos.txt](assets/photos.txt). IMG_4821.HEIC dibuat dari alps.jpg. Ikon memakai [Lucide](assets/lucide-license.txt) 0.468.0 dan decoder memakai [heic-to](assets/heic-license.txt) 1.6.7.

## Tur antarmuka

- [Login dan pemulihan](http://127.0.0.1:4173/design/#login) menggunakan contoh kredensial tetap dan ilustrasi kode QR. Lanjutkan melalui QR atau telepon, buka channel contoh, pulihkan kunci dan periksa indeks. Pilih profil di sidebar untuk mengulang.
- [My Drive](http://127.0.0.1:4173/design/#drive) menyediakan pemilihan banyak file, favorit, pindah, arsip, sembunyikan, sampah, dan pemulihan. Hidden hanya mengubah tampilan. ZIP biasa dapat menampilkan hingga 200 nama entri, tanpa ekstraksi.
- [Pending](http://127.0.0.1:4173/design/#pending) menampilkan upload yang masih ada di antrean. [Transfers](http://127.0.0.1:4173/design/#transfers) atau ⌘J menampilkan seluruh antrean. Gunakan Resume all, Pause, Retry atau Cancel. Kecepatan dan durasi disimulasikan. Download dari penampil menyimpan file melalui browser dan mencatat permintaan di riwayat demo.
- [Storage](http://127.0.0.1:4173/design/#storage) menjumlahkan ukuran file contoh dan file lokal yang selesai masuk ke drive, termasuk sampah. Diagram menunjukkan proporsi menurut kategori, bukan persentase kuota. Cache dan ruang kosong Mac memakai nilai contoh.
- [Backups](http://127.0.0.1:4173/design/#backups) memproses pilihan folder lokal untuk sesi ini. Back up membuat antrean manual. Jadwal, sinkronisasi Telegram, dan akses latar belakang belum aktif.
- Profil → Drive settings mengatur jumlah transfer paralel, perilaku upload baru, dan tampilan daftar atau grid. Seluruh perubahan hilang saat memuat ulang halaman.

## Uji pembaruan daftar dan transfer

Di halaman `qa.html`, jalankan `await checkRefresh()` untuk menguji galeri, pilihan file, riwayat folder, dan perubahan yang tiba bersamaan. Jalankan `await checkTransferControls()` untuk memeriksa jeda, lanjutkan, dan dialog pembaruan. Kedua pengujian memakai data simulasi lokal tanpa menulis ke Telegram atau memasang aplikasi.

## Uji thumbnail

Jalankan `await checkThumbnails()` di halaman QA untuk memeriksa prioritas, penghentian permintaan lama, cache memori, dan penggunaan ulang kartu saat isi drive diperbarui. Dari folder `src-tauri`, jalankan `cargo test --locked measure_thumbnail -- --ignored --nocapture` untuk membandingkan konversi lokal pada contoh HEIC yang sama. Pengukuran ini tidak mencakup jaringan Telegram.

## Uji pustaka besar

Jalankan `await checkLargeLibrary()` di `qa.html` untuk memeriksa 100.000 file contoh dalam tampilan grid dan daftar. Pengujian mengubah lebar tampilan, memeriksa posisi file pertama yang terlihat, lalu melompat ke beberapa posisi hingga file terakhir. Pengujian juga memeriksa pemulihan data folder lokal dan respons filter offline yang terlambat.
