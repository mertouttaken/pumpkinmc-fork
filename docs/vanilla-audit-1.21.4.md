# Pumpkin 1.21.4 düzeltme raporu

18 Aralık 2026 · Protokol 769 · master · İnceleme başlangıcı `2f56f0362`

İnceleme, `85b883c41..2f56f0362` aralığındaki vanilla entegrasyonlarından ve bu kodun çağırdığı envanter, dünya ve ağ işlemlerinden başladı. Aşağıdaki bulgular kaynak kodunda düzeltildi. Önem dereceleri olası oyuncu etkisini gösterir. Oyun içindeki sonuçlar henüz doğrulanmadı.

## YÜKSEK

| Sorun | Uygulanan düzeltme | Kaynak |
| --- | --- | --- |
| Varil, fırın, demleme standı, fırlatıcı ve bırakıcı kırılırken içerik önceden silinebiliyordu. | Blok değişiminde ortak depo kaldırma yolu içeriği alır, izleyicileri kapatır ve gerçek eşyaları düşürür. | [Dünya](../pumpkin/src/world/mod.rs), [depolar](../pumpkin/src/block/storage.rs) |
| Bırakıcı bir yuvayı okuyup dünyayı güncelledikten sonra aynı yuvadan başka bir eşyayı düşebiliyordu. | Seçim ve tek eşya ayırma aynı kilit altında yapılıyor. Dolu hedefte eşya önce özgün yuvaya dönüyor. | [Fırlatıcı](../pumpkin/src/block/blocks/redstone/dispenser.rs) |
| Otomasyon aynı konumda açık kişisel bir menüye veya önizleme yuvasına eşya yazabiliyordu. | Hedefin blok türü, konumu ve envanter kimliği doğrulanıyor. Üretici girişleri dokuz yuvayla sınırlı. | [Aktarım](../pumpkin/src/block/blocks/redstone/dispenser.rs) |
| Otomatik üretici kapatılınca girdiler oyuncuya iade ediliyor, yeniden başlatmada kaybolabiliyordu. | Girdiler ve devre dışı yuvalar blokla birlikte kaydediliyor. Sonuç önizlemesi kayda ve düşen eşyalara girmiyor. | [Kayıt](../pumpkin/src/server/furnaces.rs), [menü](../pumpkin/src/net/packet/play.rs) |
| Düşme hasarı aynı bekleme süresine iki kez takılıyor ve oyuncunun ölüm yolunu atlıyordu. | İniş oyuncu hasar akışına taşındı. Yalnızca dönüş veya zemin bilgisi taşıyan paketler de inişi sonuçlandırıyor. | [Hayatta kalma](../pumpkin/src/entity/survival.rs), [hareket](../pumpkin/src/net/packet/play.rs) |
| Yüksek büyü seviyelerinde Kırılmazlık ve Solungaç hesaplarında taşma veya sıfıra bölüm oluşabiliyordu. | Paydalar geniş türlerde hesaplanıyor. Dayanıklılık işlemi eşya kırılınca duruyor. | [Dayanıklılık](../pumpkin/src/entity/survival.rs), [mermiler](../pumpkin/src/entity/shots.rs) |
| Eşzamanlı kırma, TNT ateşleme veya düşen blok işlemi değişmiş bir hücreyi ezebiliyor ya da tekrar ürün oluşturabiliyordu. | Beklenen blok durumu yazma kilidi altında karşılaştırılıyor. Başarısız kırmada oyuncu istatistiği, alet aşınması ve kırma geri çağrısı atlanıyor. | [Dünya](../pumpkin/src/world/mod.rs), [TNT](../pumpkin/src/block/blocks/tnt.rs), [düşen bloklar](../pumpkin/src/entity/falling_block.rs) |
| Birden fazla oyuncu aynı köylünün eski teklifinden stok sınırını aşabiliyordu. | Ödeme öncesi ortak stok, fiyat, sonuç ve adet yeniden denetleniyor. İyileştirme bonusu ilk teklifin stok sayısını tüketmiyor. | [Köylü](../pumpkin/src/entity/mob/villager.rs), [ticaret](../pumpkin/src/net/menus.rs) |

## ORTA · Otomatik piston

Yerel `config/features.toml` dosyasında özellik açık, bekleme 10 tick ve yapışkan piston desteği kapalıydı. Bu ayarlar değiştirilmedi. Varsayılan ürün listesi şeker kamışı, bambu, kaktüs, kavun, balkabağı, yosun ve yosun gövdesini içeriyor.

- Aynı pistona art arda gelen komşu bildirimleri birden fazla hasat oluşturabiliyordu. İlk zamanlama korunuyor, uygun hedef kalmazsa bekleyen işlem iptal ediliyor.
- Bazı büyüme güncellemeleri kızıltaş bildirimi göndermiyordu. Ön hücredeki durum değişikliği de izleniyor. Rastgele blok güncellemeleri bekleyen işi olmayan çiftliklerin tekrar algılanmasına yardımcı oluyor.
- Hasat anında pistonun türü, yönü, uzama durumu ve hedef hücresi yeniden okunuyor. Kırma iptal edilirse başarılı hasat sesi çalınmıyor.
- Kavun ve balkabağı alındıktan sonra bağlı sap, tekrar meyve üretebilen olgun sapa dönüyor. Yosun kesilince su ve büyüyebilen alt uç korunuyor.
- Kaktüs kontrolünde yalnızca etkin ve kaktüse bakan otomatik piston için komşuluk istisnası uygulanıyor.
- Özel ürün listesine eklenmiş buğday, havuç, patates, pancar, tatlı meyve çalısı, Nether yumrusu ve kakao için olgunluk kontrol ediliyor.
- Normal pistonun iterek kırdığı bitkilerde eklenti kırmayı iptal ederse hareket duruyor. Komşu bildirimleri hareket planı uygulandıktan sonra yapılıyor. Böylece aynı pistonun yarım kalan bir hareketi yeniden başlatması önleniyor.

İlgili kod [piston](../pumpkin/src/block/blocks/redstone/piston.rs), [ekinler](../pumpkin/src/block/blocks/crops.rs) ve [zamanlama](../pumpkin-world/src/level.rs) dosyalarında.

## ORTA · Diğer oyun davranışları

| Alan | Değişiklik |
| --- | --- |
| Çakmak ve TNT | İkinci kullanım yolunu erişilemez kılan erken dönüş kaldırıldı. Başarılı kullanımda çakmak aşınıyor. Ateş topuyla TNT yakıldığında bir adet tüketiliyor. TNT fitilinin son tick hesabı düzeltildi. |
| Kova | Su, lav ve su basmış blokların değişiminde önceki durum doğrulanıyor. Çakışmada ayrılan kova geri veriliyor. Su basan kamp ateşi sönüyor. |
| Üretici | Kapalı yuvalar izleyiciler, sürükleme, huni ve karşılaştırıcı için ortak. Üretimde yığından çıkan boş şişe ve kovalar korunuyor. |
| Hasar | Direnç iki kez uygulanmıyor. Koruma süresinde daha güçlü darbenin farkı işleniyor. Engellenen tekrar vuruşları zırhı aşındırmıyor. |
| Kalkan ve ekipman | Kalkanın kullanıldığı el denetleniyor. Eşya değişince eski kalkan etkisi sürmüyor. Dayanıklılık eşya kayıtlarından geliyor. Tamir büyüsü kalan deneyimi birden fazla uygun eşyada kullanabiliyor. |
| Düşüş ve fizik | Bal, saman, yatak, balçık ve Zıplama Desteği iniş hesabına katıldı. Hızlı düşen bloklar aradaki katı yüzeyi veya beton tozunun karşılaştığı suyu atlamıyor. |
| Açlık ve yeniden doğma | Açlık hasarı canlı zorluk ayarını izliyor. Düşük doygunlukta doğal yenilenme geri geldi. Yeniden doğarken açlık, ölüm sayacı ve geçici etkiler temizleniyor. Dünya değişimi ücretsiz tam can vermiyor. |
| Mermiler | Oyuncu kaynaklı atışlar PvP kuralına uyuyor. Atıcının türü uçuşta korunuyor. Dünya dışındaki inci sahibini geçersiz konuma ışınlamıyor. |
| Eşya ve deneyim | Eşya yığınları bileşenleri eşleştiğinde birleşiyor. Ölü ve izleyici oyuncular eşya veya deneyim alamıyor. Aynı deneyim küresi iki kez ödül vermiyor. |
| Köylüler | Üreme tek eşleştirme yoluna taşındı. Bebek ve ölü köylülerin ticaret açması engellendi. Barışçıl zorlukta baskın başlatılmıyor. |
| Oyun kuralları | Uyku yüzdesi, yaratık ganimeti, yaratıkların bloklara zarar vermesi ve patlamalardaki blok ganimeti ilgili işlem yollarına bağlandı. Creeper hasarı etkin zorluğu kullanıyor. |

## DÜŞÜK

- Özel bileşenli eşyalar ana envanter dolduğunda boş ikinci ele kendiliğinden yerleşmiyor.
- Ölüm konumunun negatif koordinatları en yakın tam sayıya yuvarlamak yerine içinde bulunulan bloğa göre hesaplanıyor.
- Etkisiz kalan blok yazmaları başarılı değişiklik olarak raporlanmıyor. Kabarcık sütununda aynı durum korunursa kova geri veriliyor.

## Doğrulama ve sınırlar

34 Rust dosyasında değişiklik yapıldı. Bağımsız GPT-6.2-Sol xhigh incelemesinde üreticinin kapalı yuvaları, ortak stok, hasar bekleme süresi, pistonun yeniden tetiklenmesi ve kova işlemlerinin kilit sırası kontrol edildi. Ekinlerin komşu blok bilgisini iki kez kullanırken oluşan Rust sahiplik hatası derleyici ve inceleme tarafından saptandı. İlk erişim ödünç alma olarak düzeltildi. Son `cargo check --offline -p pumpkin -j 3`, değiştirilen Rust dosyalarının `rustfmt --check` kontrolü ve `git diff --check` başarılı. Cargo, `pumpkin/Cargo.toml` içindeki `tauri-winres` için önceden mevcut olan kullanılmayan bağımlılık uyarısını verdi. Kullanıcının isteğiyle test, sunucu veya oyun başlatılmadı.

Özellikle art arda iki hasat, dolu hedef, iki oyuncunun aynı üreticiyi veya köylüyü kullanması, yeniden başlatma sonrası envanter ve ölümden sonra yeniden giriş oyun içinde doğrulanmalı. Fırın otomasyonunda üstten giriş destekleniyor. Yan taraftan yakıt aktarımı bu kapsamda tamamlanmadı. Otomatik piston, mevcut tasarımdaki doğrudan hasat ve ses davranışını koruyor. Rastgele güncellemeler kapalıyken, bekleyen işi olmayan eski çiftliklerin yeniden algılanması için komşu güncellemesi gerekir.
