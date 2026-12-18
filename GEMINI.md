# Gemini için kod inceleme kuralları

Bu depo Minecraft Java 1.21.4, protokol 769 kullanıyor. Değişiklik yapmadan önce [proje hafızasını](memory.md) ve [vanilla hata raporunu](docs/vanilla-audit-1.21.4.md) oku.

**Bir özelliğe “tamamlandı” demeden önce oyuncunun yaptığı işlemden kalıcı kayda kadar bütün akışı izle.** Derlenen kodda eşya kaybı, çift hasar hesabı ve ilk hasattan sonra duran çiftlikler bulduk. Bir sonraki değişiklikte aşağıdaki hataları tekrarlama.

## YÜKSEK · Eşya kaybı ve çoğaltma

### Eşyayı kullanmadan önce ayır

[Dispenser ve dropper](pumpkin/src/block/blocks/redstone/dispenser.rs) eski akışta yığını kopyalıyor, birkaç `.await` sonrasında aynı yuva numarasından bir eşya eksiltiyordu. Bu sırada oyuncu yuvaya başka bir eşya koyabiliyordu.

- Seçimi ve tek eşya ayırmayı aynı envanter kilidi altında yap. Dünya çağrılarından önce kilidi bırak.
- Hedef doluysa özgün yuvaya geri koy. Yuva değişmişse uygun yığın veya boş yuva ara. Eşyanın kaybolmasına izin verme.
- `ItemStack` eşitliği adet bilgisini karşılaştırmıyor. Ticaret fiyatı, teslim edilen miktar ve kalan adet için ayrıca kontrol yap.
- İsim, büyü, hasar ve diğer bileşenleri koru. Dolu kovayı, boş şişeyi ve üretim artığını da eşya hesabına dahil et.

### Menüyü kapatmak ile bloğu kırmayı ayır

[Depo kodunda](pumpkin/src/block/storage.rs) blok kırıldığında içerik düşürülmeden silinebiliyordu. [Üretici menüsü](pumpkin/src/net/packet/play.rs) kapandığında girdiler kişisel üretim masası girdileri gibi iade ediliyordu.

- Bir eşyanın sahibini belirle. Oyuncu, blok ve geçici menü farklı yaşam döngülerine sahip.
- Crafter için 0–8 giriş, 9 önizleme yuvası. Önizlemeyi kaydetme, taşıma, iade etme veya düşürme.
- Devre dışı yuva bilgisi aynı bloğu açan herkeste ortak olmalı. Tıklama, sürükleme sonu, huni, bırakıcı, karşılaştırıcı ve yeniden yükleme yollarını birlikte kontrol et.
- Aynı köylüyle iki oyuncu ticaret yaptığında ortak stoğu ödeme anında yeniden doğrula. Menü açılırken alınan kopya eskiyebilir.

### Dünya değişmişse eski kararı uygulama

[Blok yazma yolunda](pumpkin/src/world/mod.rs) bir konumu okumakla yazmak arasında eklenti çalışabilir veya başka bir oyuncu bloğu değiştirebilir.

- Önceki duruma bağlı işlemlerde `replace_block_state` ve `break_if_unchanged` işlevlerini kullan. Sonucu mutlaka değerlendir.
- Kırma iptal edilirse ganimet, istatistik, aşınma, başarı sesi veya ikinci bir blok oluşturma.
- TNT bloğunu başarıyla kaldırdıktan sonra tek patlayıcı oluştur. Düşen blokların çıkış ve iniş noktalarını ayrı ayrı doğrula.
- Dünya okuma kilidini tutarken aynı kilidi tekrar alan bir async işlev çağırma. Araya giren yazıcı her iki işlemi de durdurabilir. Gerektiğinde dünyanın `Arc` kopyasını alıp koruyucuyu bırak.

## YÜKSEK · Hasar hesabı ve sunucu kararlılığı

[Oyuncu](pumpkin/src/entity/player.rs), [canlı varlık](pumpkin/src/entity/living.rs) ve [hayatta kalma](pumpkin/src/entity/survival.rs) katmanlarını birlikte incele. Düşme hasarı iki bekleme kontrolünden geçince ikinci kontrol ilk darbeyi engelliyordu. Direnç de iki kez uygulanıyordu.

- Her bağışıklık, bekleme süresi ve hasar azaltma işleminin tek sorumlusu olsun. Direnç I için başka azaltıcı yokken 10 hasar 8 olmalı. İkinci kez azaltılırsa 6,4 olur.
- Aynı koruma süresinde önce 4, sonra 7 ham hasar gelirse ikinci hesap 3 üzerinden başlamalı. Reddedilen darbede zırhı aşındırma.
- Oyuncunun aldığı hasarı oyuncu yolundan geçir. Oyun kuralları, emilim, totem, ölüm ve eşya düşürme işlemlerini atlama.
- Büyü seviyesi `u8` ise 255 değerini hesaba kat. Önce türü genişlet, sonra 1 ekle. Mod alma ve bölmede sıfır payda oluşturma.

## ORTA · Otomatik piston ve çakmak

[Piston](pumpkin/src/block/blocks/redstone/piston.rs), [ekinler](pumpkin/src/block/blocks/crops.rs) ve [zamanlayıcı](pumpkin-world/src/level.rs) tek bir hasat döngüsü oluşturuyor. İlk hasattan sonra ikinci ürünün nasıl büyüyeceğini kaynakta göster.

1. Aynı hedefe gelen komşu bildirimleri tek bekleyen işlem bırakmalı. İlk hasat zamanını sürekli ileri atma.
2. Ürün kaldırılırsa işi iptal et. Süre dolunca pistonun yönünü, uzama durumunu ve önündeki ürünü tekrar doğrula.
3. Kızıltaşla çalışan normal pistonun hareketi bitmeden aynı pistonu yeniden tetikleme. Özellik kapalıyken özel hasat kurallarını uygulama.
4. Kavun ve balkabağı alınınca sapın tekrar meyve verebildiğini, yosun kesilince alttaki ucun büyüyebildiğini kontrol et.
5. [Çakmak kullanımında](pumpkin/src/net/packet/play.rs) aynı eşyayı işleyen bütün erken dönüşleri ara. TNT, kamp ateşi ve havada ateş yakma yollarında başarılı kullanımı bir kez say. Başarısız kullanımda aleti aşındırma.

## Teslimden önce

- `git status --short` ve `git diff` ile kapsamı kontrol et. Kullanıcıya ait yerel ayarları, dünyaları ve ilgisiz belgeleri commit’e ekleme.
- Bu çalışma için kullanıcı testleri kendisi yapıyor. Yeni talimat gelene kadar test, sunucu veya oyun başlatma. Kaynak incelemesi, `cargo check --offline -p pumpkin -j 3`, değişen Rust dosyalarında `rustfmt --edition 2024 --config skip_children=true --check` ve `git diff --check` kullan.
- Tamamlanan fazlarda [memory.md](memory.md) içindeki bağımsız inceleme ve Git akışını uygula. Bulguları **YÜKSEK**, **ORTA**, **DÜŞÜK** olarak bildir.
- Raporda düzeltmeyi, doğrulama yöntemini ve kalan riski ayrı yaz. Oyun içinde çalıştırmadığın davranış için “oyunda doğrulandı” veya “tam vanilla uyumu” iddiasında bulunma.
