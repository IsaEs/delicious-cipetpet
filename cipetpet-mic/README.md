# Cipetpet DemoApp

Türkçe ve İngilizce konuşmayı yerel olarak yazıya döken GPUI denemesi.
macOS 14+ Apple Silicon ve Windows x64 için hazırlanmıştır. Arşivi çıkarıp
Cipetpet uygulamasını açın. İlk kullanımda sunulan indir düğmesi Duyu-small
INT8 ve ONNX Runtime CPU kurulumunu yapar. 130 MB boş alan bırakın.
Aynı kullanıcıdaki Cipetpet CLI kurulumu da kullanılabilir.

- **Örnekle dene** ile ses girişi olmadan modeli kontrol edin.
- **Kaydı başlat** veya boşluk tuşuyla varsayılan mikrofonu açın. İzin istendiğinde
  mikrofon erişimi verin. En uzun kayıt 120 saniyedir.
- Konuşurken yaklaşık 850 ms aralıklarla CTC tahmini güncellenir. Uzun
  konuşmalarda önceki bölümler sabitlenir. **Kaydı bitir** tüm sesi yeniden
  işler. Bu nedenle son metin geçici tahminden farklı olabilir.
- **Dosya aç** WAV kabul eder. Mac ayrıca M4A gibi Core Audio biçimlerini
  okuyabilir. En fazla 10 dakika ve Mac'te 50 milyon örnek.
- Ses bellekte işlenir. Mikrofon sesi diske veya sunucuya gönderilmez.
  Kopyala ile sonucu panoya alın. Yeni kayıt önceki metnin yerini alır.

Model [Duyu-small](https://huggingface.co/KaanAydinli/Duyu-small) Apache-2.0,
[ONNX Runtime](https://github.com/microsoft/onnxruntime) MIT. İki bağımlılık da
ilk kurulumda ayrıca indirilir. Demo yerel test amaçlıdır. Apple noter onayı
ve Windows yayıncı imzası yoktur.

## Kaynaktan derleme

Depo kökünden cipetpet-mic dizinine geçin. Rust 1.92+ kullanın.
Mac için Xcode ve Metal araçlarıyla ./build-app.sh çalıştırın.
Windows için MSVC ve Windows SDK ile cargo build --release --locked
ardından PowerShell ile ./build-windows.ps1 çalıştırın.
