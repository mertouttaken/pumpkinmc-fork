# Protokol 769 uygulama planı

| Faz | Kapsam                                 | Paket |
| --- | -------------------------------------- | ----- |
| ✅ 1 | Bağlantı, hareket ve dünya bilgileri   | 16    |
| ✅ 2 | Oturum, eklentiler ve kaynak paketleri | 21    |
| ✅ 3 | Envanter, menüler ve tarifler          | 26    |
| ✅ 4 | Entity, araçlar ve kamera              | 17    |
| ✅ 5 | Sohbet, TAB ve scoreboard              | 13    |
| ✅ 6 | Dünya, yönetim ve tanılama             | 22    |
| ✅ 7 | İstatistikler ve ilerlemeler           | 7     |

Başlangıç kapsamı [paket denetimindeki](protocol-1.21.4.md) 75 eksik ve 47 kısmi kayıttır. Paketler yön ve aşamaya göre ayrı sayılır. Bir kaydı kapatmak için kodlama veya çözümleme, gerçek gönderim veya işleme yolu ve gerekli durum kontrolleri bulunmalıdır. Derleme, oyun içi doğrulama yerine geçmez.

## Devralacak geliştirici için

Minecraft Java 1.21.4, protokol 769, dal `master`. Yedi fazın tamamı (122 başlangıç kaydı, toplam 234/234 paket) kodlandı. Kalan eksik veya kısmi kayıt yok.

**Sıradaki adım** — Oyun içi ve bağlantı testleri kullanıcı tarafından yürütülecek; her fazdaki kapsam sınırları aşağıda ayrı ayrı belirtildi.

Her faz sonunda bu tablodaki durumları ve denetim raporundaki sayıları birlikte güncelle. Başlangıç sütununu koru. Derleme, bağlantı kontrolü ve oyun içi doğrulamayı ayrı belirt. Kullanıcı oyun içi testleri kendisi yapıyor. Çalışma düzeni için [memory.md](../memory.md) dosyasına bak.

## Faz 1 · Bağlantı, hareket ve ilk dünya bilgileri (16)

Yapılandırma sorguları tek kullanımlık kimlikle eşleşmeli. Sunulan çekirdek paket doğrulanmalı, oyuncu tercihleri korunmalı ve ilk dünya bilgileri girişte iletilmeli. Hareketin iki bayrağı birbirinden bağımsız işlenmeli.

| Yön | Aşama | ID | Paket | Başlangıç | Durum |
|---|---|---|---|---|---|
| Sunucuya | config | `0x00` | `client_information` | Kısmi | Kodlandı |
| Sunucuya | config | `0x04` | `keep_alive` | Eksik | Kodlandı |
| Sunucuya | config | `0x05` | `pong` | Eksik | Kodlandı |
| Sunucuya | config | `0x07` | `select_known_packs` | Kısmi | Kodlandı |
| Sunucuya | play | `0x0C` | `client_information` | Kısmi | Kodlandı |
| Sunucuya | play | `0x1C` | `move_player_pos` | Kısmi | Kodlandı |
| Sunucuya | play | `0x1D` | `move_player_pos_rot` | Kısmi | Kodlandı |
| Sunucuya | play | `0x1E` | `move_player_rot` | Kısmi | Kodlandı |
| Sunucuya | play | `0x1F` | `move_player_status_only` | Kısmi | Kodlandı |
| İstemciye | config | `0x04` | `keep_alive` | Eksik | Kodlandı |
| İstemciye | config | `0x05` | `ping` | Eksik | Kodlandı |
| İstemciye | config | `0x0C` | `update_enabled_features` | Eksik | Kodlandı |
| İstemciye | play | `0x0B` | `change_difficulty` | Kısmi | Kodlandı |
| İstemciye | play | `0x59` | `set_chunk_cache_radius` | Eksik | Kodlandı |
| İstemciye | play | `0x5B` | `set_default_spawn_position` | Eksik | Kodlandı |
| İstemciye | play | `0x69` | `set_simulation_distance` | Eksik | Kodlandı |

**Kontrol sonucu** — Release derlemesi ve geçici 1.21.4 sunucusuyla bağlantı kontrolü geçti. Test istemcisi yapılandırma sorgularına yanıt verdi, özellik listesini ve etiketleri doğruladı. Oyun aşamasında görüş mesafesi, simülasyon mesafesi, zorluk ve doğma noktası paketlerini okudu. Dört hareket türünün oyun içi davranışı ve mob hızı ölçülmedi.

## Faz 2 · Oturum, eklentiler ve kaynak paketleri (21)

Önce cookie isteklerini aşama ve anahtarla ilişkilendir. Ardından kanal verisi, kaynak paketi UUID ve durum geçişleri, yeniden yapılandırma ve sunucu aktarımını bağla. İstemciden gelen içerikleri günlüklere yazma.

| Yön | Aşama | ID | Paket | Başlangıç | Durum |
|---|---|---|---|---|---|
| Sunucuya | login | `0x02` | `custom_query_answer` | Kısmi | Kodlandı |
| Sunucuya | login | `0x04` | `cookie_response` | Kısmi | Kodlandı |
| Sunucuya | config | `0x01` | `cookie_response` | Kısmi | Kodlandı |
| Sunucuya | config | `0x02` | `custom_payload` | Kısmi | Kodlandı |
| Sunucuya | play | `0x0E` | `configuration_acknowledged` | Eksik | Kodlandı |
| Sunucuya | play | `0x13` | `cookie_response` | Kısmi | Kodlandı |
| Sunucuya | play | `0x2F` | `resource_pack` | Kısmi | Kodlandı |
| İstemciye | login | `0x05` | `cookie_request` | Kısmi | Kodlandı |
| İstemciye | config | `0x00` | `cookie_request` | Kısmi | Kodlandı |
| İstemciye | config | `0x08` | `resource_pack_pop` | Eksik | Kodlandı |
| İstemciye | config | `0x0A` | `store_cookie` | Kısmi | Kodlandı |
| İstemciye | config | `0x0B` | `transfer` | Kısmi | Kodlandı |
| İstemciye | config | `0x0F` | `custom_report_details` | Eksik | Kodlandı |
| İstemciye | play | `0x16` | `cookie_request` | Kısmi | Kodlandı |
| İstemciye | play | `0x19` | `custom_payload` | Eksik | Kodlandı |
| İstemciye | play | `0x4A` | `resource_pack_pop` | Eksik | Kodlandı |
| İstemciye | play | `0x4B` | `resource_pack_push` | Eksik | Kodlandı |
| İstemciye | play | `0x70` | `start_configuration` | Eksik | Kodlandı |
| İstemciye | play | `0x72` | `store_cookie` | Kısmi | Kodlandı |
| İstemciye | play | `0x81` | `custom_report_details` | Eksik | Kodlandı |
| İstemciye | play | `0x82` | `server_links` | Kısmi | Kodlandı |

**Kullanım** — Rust eklentileri giriş ve yapılandırma sırasında [SessionEvent](../pumpkin/src/net/session.rs) olayının engelleyici dinleyicisinde `actions` listesine istek ekleyebilir. Oyun sırasında `Client::play_action`, `push_play_pack` ve `start_configuration` kullanılır. Sunucu bağlantıları etkinse oyuncuya girişte gönderilir. Cookie sınırı 5120 bayttır. Yeniden yapılandırma için bekleyen cookie ve kaynak paketi işlemlerinin tamamlanması gerekir.

**Doğrulama** — `cargo check --offline -p pumpkin` uyarılarla tamamlandı. Değişen Rust dosyalarında `rustfmt --check` geçti. Test çalıştırılmadı. Bağlantı ve oyun içi kontroller kullanıcıya ait.

## Faz 3 · Envanter, menüler ve tarifler (26)

Pencere kimliği, imleç, sunucu envanteri, kitaplar, iş istasyonları ve tarifler için 26 paket yolu bağlandı. Kod kapsamı oyun içi uyumluluktan ayrı izlenir.

| Yön | Aşama | ID | Paket | Başlangıç | Durum |
|---|---|---|---|---|---|
| Sunucuya | play | `0x02` | `bundle_item_selected` | Kısmi | Kodlandı |
| Sunucuya | play | `0x0F` | `container_button_click` | Kısmi | Kodlandı |
| Sunucuya | play | `0x10` | `container_click` | Kısmi | Kodlandı |
| Sunucuya | play | `0x11` | `container_close` | Kısmi | Kodlandı |
| Sunucuya | play | `0x12` | `container_slot_state_changed` | Eksik | Kodlandı |
| Sunucuya | play | `0x16` | `edit_book` | Eksik | Kodlandı |
| Sunucuya | play | `0x22` | `pick_item_from_block` | Kısmi | Kodlandı |
| Sunucuya | play | `0x23` | `pick_item_from_entity` | Kısmi | Kodlandı |
| Sunucuya | play | `0x25` | `place_recipe` | Eksik | Kodlandı |
| Sunucuya | play | `0x2C` | `recipe_book_change_settings` | Kısmi | Kodlandı |
| Sunucuya | play | `0x2D` | `recipe_book_seen_recipe` | Kısmi | Kodlandı |
| Sunucuya | play | `0x2E` | `rename_item` | Eksik | Kodlandı |
| Sunucuya | play | `0x31` | `select_trade` | Eksik | Kodlandı |
| Sunucuya | play | `0x32` | `set_beacon` | Eksik | Kodlandı |
| Sunucuya | play | `0x3C` | `use_item_on` | Kısmi | Kodlandı |
| Sunucuya | play | `0x3D` | `use_item` | Kısmi | Kodlandı |
| İstemciye | play | `0x17` | `cooldown` | Eksik | Kodlandı |
| İstemciye | play | `0x2E` | `merchant_offers` | Eksik | Kodlandı |
| İstemciye | play | `0x34` | `open_book` | Eksik | Kodlandı |
| İstemciye | play | `0x39` | `place_ghost_recipe` | Eksik | Kodlandı |
| İstemciye | play | `0x44` | `recipe_book_add` | Eksik | Kodlandı |
| İstemciye | play | `0x45` | `recipe_book_remove` | Eksik | Kodlandı |
| İstemciye | play | `0x46` | `recipe_book_settings` | Eksik | Kodlandı |
| İstemciye | play | `0x5A` | `set_cursor_item` | Eksik | Kodlandı |
| İstemciye | play | `0x66` | `set_player_inventory` | Eksik | Kodlandı |
| İstemciye | play | `0x7E` | `update_recipes` | Eksik | Kodlandı |

[Menü işlemleri](../pumpkin/src/net/menus.rs) ile [tarif defteri](../pumpkin/src/net/recipes.rs) sunucu verisini kullanır. Oyuncu ayarları, görülen ve eklentilerin gizlediği tarifler oyuncu NBT kaydında tutulur. Tarif kimlikleri depodaki tarif sırasına bağlıdır.

**Kapsam sınırları** — Üretim defteri normal şekilli ve şekilsiz tarifleri içerir. Özel bileşenli sonuçlar, taş kesici kataloğu ve fırına otomatik yerleştirme kapsam dışındadır. Tüccarlar iki sabit teklif kullanır. Örs ad değiştirmeyi destekler. Fener seçilen etkiyi ödeme yapan oyuncuya süreli uygular. Sürekli alan etkisi, üretici bloğunun redstone otomasyonu ve kalıcı üretici yuvaları bekliyor.

**Doğrulama** — `cargo check --offline -p pumpkin` uyarılarla tamamlandı. Değişen Rust dosyalarında `rustfmt --check` geçti. Test çalıştırılmadı. Bağlantı ve oyun içi doğrulamayı kullanıcı yapacak.

## Faz 4 · Varlıklar, araçlar ve kamera (17)

Önce hareket, araç konumu ve kamera takibini bağla. İzleyici hedefi ayrıldığında kamera oyuncuya dönmeli. Ardından varlık nitelikleri, sesler, bağlantılar ve savaş durumunu senkronize et.

| Yön | Aşama | ID | Paket | Başlangıç | Durum |
|---|---|---|---|---|---|
| Sunucuya | play | `0x18` | `interact` | Kısmi | Kodlandı |
| Sunucuya | play | `0x20` | `move_vehicle` | Kısmi | Kodlandı |
| Sunucuya | play | `0x28` | `player_command` | Kısmi | Kodlandı |
| Sunucuya | play | `0x3B` | `teleport_to_entity` | Eksik | Kodlandı |
| İstemciye | play | `0x00` | `bundle_delimiter` | Eksik | Kodlandı |
| İstemciye | play | `0x20` | `entity_position_sync` | Eksik | Kodlandı |
| İstemciye | play | `0x31` | `move_minecart_along_track` | Eksik | Kodlandı |
| İstemciye | play | `0x33` | `move_vehicle` | Eksik | Kodlandı |
| İstemciye | play | `0x3C` | `player_combat_end` | Eksik | Kodlandı |
| İstemciye | play | `0x3D` | `player_combat_enter` | Eksik | Kodlandı |
| İstemciye | play | `0x41` | `player_look_at` | Eksik | Kodlandı |
| İstemciye | play | `0x43` | `player_rotation` | Eksik | Kodlandı |
| İstemciye | play | `0x57` | `set_camera` | Eksik | Kodlandı |
| İstemciye | play | `0x5E` | `set_entity_link` | Eksik | Kodlandı |
| İstemciye | play | `0x6E` | `sound_entity` | Kısmi | Kodlandı |
| İstemciye | play | `0x7C` | `update_attributes` | Eksik | Kodlandı |
| İstemciye | play | `0x80` | `projectile_power` | Eksik | Kodlandı |

[Varlık eşitleme](../pumpkin/src/entity/sync.rs), [araç hareketi](../pumpkin/src/entity/riding.rs) ve [paket tanımları](../pumpkin-protocol/src/client/play/tracking.rs) üzerinden 17 paket yolu bağlandı. Doğma paketleri `bundle_delimiter` ile atomik kuyruk öğesi olarak gönderilir.

**Kapsam sınırları** — İzleyici kamerası hedef öldüğünde, ayrıldığında, oyun modu değiştiğinde veya ışınlanmada oyuncuya döner. Kayış bağlantıları çalışma zamanında izlenir, dünya kaydında kalıcı tutulmaz. `move_minecart_along_track`, `minecart_improvements` yapılandırma bayrağı etkinken gönderilir. Nitelik eşitlemesi canlı varlıklarda `max_health`, oyuncuda `block_interaction_range` ve `max_health` alanlarını kapsar.

**Doğrulama** — `cargo check --offline -p pumpkin` mevcut paket uyarılarıyla hatasız tamamlandı. Değişen Rust dosyalarında `rustfmt --edition 2024 --check` geçti. Test çalıştırılmadı. Bağlantı ve oyun içi doğrulamayı kullanıcı yapacak.

## Faz 5 · Sohbet, oyuncu listesi ve skorlar (13)

Önce profil ve sohbet oturumu doğrulamasını tamamla. Onay zinciri ve imzalar doğrulanmadan güvenli sohbet bildirme. Ardından komutlar, takım üyeliği, skorlar ve oyuncu listesini bağla.

| Yön | Aşama | ID | Paket | Başlangıç | Durum |
|---|---|---|---|---|---|
| Sunucuya | play | `0x04` | `chat_ack` | Eksik | Kodlandı |
| Sunucuya | play | `0x06` | `chat_command_signed` | Kısmi | Kodlandı |
| Sunucuya | play | `0x07` | `chat` | Kısmi | Kodlandı |
| Sunucuya | play | `0x08` | `chat_session_update` | Eksik | Kodlandı |
| İstemciye | config | `0x06` | `reset_chat` | Eksik | Kodlandı |
| İstemciye | play | `0x11` | `commands` | Kısmi | Kodlandı |
| İstemciye | play | `0x18` | `custom_chat_completions` | Eksik | Kodlandı |
| İstemciye | play | `0x1C` | `delete_chat` | Eksik | Kodlandı |
| İstemciye | play | `0x3B` | `player_chat` | Kısmi | Kodlandı |
| İstemciye | play | `0x40` | `player_info_update` | Kısmi | Kodlandı |
| İstemciye | play | `0x49` | `reset_score` | Kısmi | Kodlandı |
| İstemciye | play | `0x67` | `set_player_team` | Kısmi | Kodlandı |
| İstemciye | play | `0x74` | `tab_list` | Eksik | Kodlandı |

[Sohbet doğrulama](../pumpkin/src/net/chat.rs), [skor tablosu](../pumpkin/src/world/scoreboard.rs) ve [sohbet/TAB paketleri](../pumpkin-protocol/src/client/play/chat.rs) üzerinden 13 paket yolu bağlandı. `chat_session_update` çevrimiçi modda Mojang `playerCertificateKeys` ile RSA-SHA1 doğrulaması yapar; doğrulanmamış imzalar hiçbir zaman güvenli sohbet olarak iletilmez ve çevrimdışı/imzasız mesajlar `disguised_chat` üzerinden gönderilir.

**Kapsam sınırları** — Güvenli sohbet sertifika doğrulaması `online_mode` ve `api.minecraftservices.com/publickeys` erişimine bağlıdır. Skor tablosu, hedefler, gösterim yuvaları ve takımlar dünya klasöründe `pumpkin-scoreboard-v1.json` olarak kalıcı tutulur; `/scoreboard` ve `/team` komutları (seviye 2) etkindir.

**Doğrulama** — `cargo check --offline -p pumpkin` mevcut paket uyarılarıyla hatasız tamamlandı. Değişen Rust dosyalarında `rustfmt --edition 2024 --check` geçti. Test çalıştırılmadı. Bağlantı ve oyun içi doğrulamayı kullanıcı yapacak.

## Faz 6 · Dünya, yönetim ve tanılama (22)

Önce yetki ve dünya sınırı denetimlerini uygula. Sorgularda işlem kimliklerini eşleştir. Ardından chunk ışığı, biyom, blok verileri, yönetim blokları ve tick durum geçişlerini ele al.

| Yön | Aşama | ID | Paket | Başlangıç | Durum |
|---|---|---|---|---|---|
| Sunucuya | play | `0x01` | `block_entity_tag_query` | Eksik | Kodlandı |
| Sunucuya | play | `0x03` | `change_difficulty` | Eksik | Kodlandı |
| Sunucuya | play | `0x15` | `debug_sample_subscription` | Eksik | Kodlandı |
| Sunucuya | play | `0x17` | `entity_tag_query` | Eksik | Kodlandı |
| Sunucuya | play | `0x19` | `jigsaw_generate` | Eksik | Kodlandı |
| Sunucuya | play | `0x1B` | `lock_difficulty` | Eksik | Kodlandı |
| Sunucuya | play | `0x27` | `player_action` | Kısmi | Kodlandı |
| Sunucuya | play | `0x2B` | `pong` | Kısmi | Kodlandı |
| Sunucuya | play | `0x34` | `set_command_block` | Eksik | Kodlandı |
| Sunucuya | play | `0x35` | `set_command_minecart` | Eksik | Kodlandı |
| Sunucuya | play | `0x37` | `set_jigsaw_block` | Eksik | Kodlandı |
| Sunucuya | play | `0x38` | `set_structure_block` | Eksik | Kodlandı |
| İstemciye | play | `0x0E` | `chunks_biomes` | Eksik | Kodlandı |
| İstemciye | play | `0x1B` | `debug_sample` | Eksik | Kodlandı |
| İstemciye | play | `0x28` | `level_chunk_with_light` | Kısmi | Kodlandı |
| İstemciye | play | `0x2B` | `light_update` | Eksik | Kodlandı |
| İstemciye | play | `0x2D` | `map_item_data` | Kısmi | Kodlandı |
| İstemciye | play | `0x37` | `ping` | Eksik | Kodlandı |
| İstemciye | play | `0x75` | `tag_query` | Eksik | Kodlandı |
| İstemciye | play | `0x78` | `ticking_state` | Eksik | Kodlandı |
| İstemciye | play | `0x79` | `ticking_step` | Eksik | Kodlandı |
| İstemciye | play | `0x7F` | `update_tags` | Eksik | Kodlandı |

[Dünya/yönetim işleyicileri](../pumpkin/src/net/world_admin.rs), [chunk/ışık paketleri](../pumpkin-protocol/src/client/play/chunk_data.rs) ve [yönetim paketleri](../pumpkin-protocol/src/client/play/world_admin.rs) üzerinden 22 paket yolu bağlandı. Yönetim blokları, NBT sorguları, zorluk ve tanılama abonelikleri seviye-2 yetki ve dünya sınırı denetiminden geçer.

**Kapsam sınırları** — Yönetim bloğu NBT verileri (komut, jigsaw, yapı bloğu, komut vagonu) ve özel chunk biyomları dünya klasöründe `pumpkin-admin-v1.json` olarak kalıcı tutulur. Işık hesaplaması chunk içinde tam 3B BFS blok ve gökyüzü ışık yayılımı (opaklık/parlaklık tablolu) üretir ve blok değişikliklerinde tick başına tek `CLightUpdate` ile izleyen oyunculara yayınlanır; chunk sınırları arası ışık geçişi kapsam dışındadır. Yapı/jigsaw şablon dosyası üretimi ve otomatik redstone komut bloğu yürütmesi ayrıca geliştirilebilir.

**Doğrulama** — `cargo check --offline -p pumpkin` mevcut paket uyarılarıyla hatasız tamamlandı. Değişen Rust dosyalarında `rustfmt --edition 2024 --check` geçti. Test çalıştırılmadı. Bağlantı ve oyun içi doğrulamayı kullanıcı yapacak.

## Faz 7 · İlerleme, istatistik ve arayüz (7)

İstatistikleri ve ilerlemeleri oyuncu verisine bağla. Yeniden girişte durum korunmalı. Ardından başlık sürelerini ve sunucu bilgilerini destekle.

| Yön | Aşama | ID | Paket | Başlangıç | Durum |
|---|---|---|---|---|---|
| Sunucuya | play | `0x0A` | `client_command` | Kısmi | Kodlandı |
| Sunucuya | play | `0x30` | `seen_advancements` | Eksik | Kodlandı |
| İstemciye | play | `0x04` | `award_stats` | Eksik | Kodlandı |
| İstemciye | play | `0x4F` | `select_advancements_tab` | Eksik | Kodlandı |
| İstemciye | play | `0x50` | `server_data` | Eksik | Kodlandı |
| İstemciye | play | `0x6D` | `set_titles_animation` | Eksik | Kodlandı |
| İstemciye | play | `0x7B` | `update_advancements` | Eksik | Kodlandı |

[İlerleme ve istatistik modülü](../pumpkin/src/net/progression.rs), [protokol tanımları](../pumpkin-protocol/src/client/play/progression.rs), [sunucu önbelleği](../pumpkin/src/server/connection_cache.rs) ve [`/title` komutu](../pumpkin/src/command/commands/title.rs) üzerinden son 7 paket yolu bağlandı. İstatistikler (`PumpkinStats`), ilerleme kriter zamanları (`PumpkinAdvancements`) ve seçili ilerleme sekmesi (`PumpkinAdvancementTab`) oyuncu NBT verisinde saklanır ve yeniden girişte geri yüklenir.

**Kapsam sınırları** — Varsayılan ilerleme ağacı kök ilerlemeyi (`minecraft:story/root`) otomatik verir; tam vanilla ilerleme kataloğu ve tüm istatistik kategorilerinin tetikleyicileri eklentiler veya sonraki içerik güncellemeleriyle genişletilebilir.

**Doğrulama** — `cargo check --offline -p pumpkin` mevcut paket uyarılarıyla hatasız tamamlandı. Değişen Rust dosyalarında `rustfmt --edition 2024 --check` geçti. Test çalıştırılmadı. Bağlantı ve oyun içi doğrulamayı kullanıcı yapacak.
