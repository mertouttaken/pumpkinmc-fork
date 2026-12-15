# Minecraft Java 1.21.4 paket denetimi

Pumpkin çatalı • Protokol 769 • 15 Aralık 2026

[Kimlik listesi](../assets/packets.json) içindeki 234 yön, aşama ve paket birleşimi incelendi. İstemciden sunucuya 78, sunucudan istemciye 156 kayıt var. El sıkışma aşamasında yalnızca istemci paket gönderir. Sayımlar kaynak koduna dayanır. Fazların başlangıç durumları [uygulama planında](packet-phases.md) korunur. Tüm paketler için uçtan uca test yapılmadı.

## Kapsam nasıl okunur?

- **Bağlı** satırlarında ilgili aşamada bir alıcı veya gönderim yolu bulundu. Bu sınıf bütün alanların, oyun kurallarının ve uç durumların doğrulandığı anlamına gelmez.
- **Kısmi** satırlarında belirli bir alt işlem, kalıcılık, doğrulama veya gönderim bağlantısı eksik. Tek başına tanımlanmış paket türü de bu sınıfta.
- **Eksik** satırlarında pakete özgü bir işlem yolu bulunamadı. Bazı paketlere yalnız belirli özellikler etkin olduğunda ihtiyaç duyulur.
- Play aşamasındaki [PacketReceiveEvent ve PacketSendEvent](../pumpkin/src/plugin/api/events/network.rs) ham gövdeye erişim ve iptal olanağı sağlar. Var olan giriş veya çıkış trafiğiyle çalışır. Bu olayların varlığı sınıflandırmayı değiştirmez. Bir kayıt için gönderim yoksa gönderim olayı da kendiliğinden oluşmaz.

## Aşama özeti

| Yön | Aşama | Bağlı | Kısmi | Eksik | Toplam |
|---|---|---:|---:|---:|---:|
| Sunucuya | handshake | 1 | 0 | 0 | 1 |
| Sunucuya | status | 2 | 0 | 0 | 2 |
| Sunucuya | login | 5 | 0 | 0 | 5 |
| Sunucuya | config | 8 | 0 | 0 | 8 |
| Sunucuya | play | 62 | 0 | 0 | 62 |
| İstemciye | status | 2 | 0 | 0 | 2 |
| İstemciye | login | 6 | 0 | 0 | 6 |
| İstemciye | config | 17 | 0 | 0 | 17 |
| İstemciye | play | 131 | 0 | 0 | 131 |
| **Toplam** | Tümü | 234 | 0 | 0 | 234 |

## Kaynaklar ve farklar

Spigot API 1.21.4 kaynak arşivinde (`spigot-api214-sources.jar`) Bukkit olayları ve `org/bukkit/plugin/messaging/PluginMessageListener.java` gibi eklenti arayüzleri yer alıyor. Bir Bukkit olayı birden fazla paketten doğabilir. Ağ kimlikleri için [Pumpkin üreticisinin](../pumpkin-data/build/packet.rs) kullandığı sıralama esas alındı. Yerel `proto214.yml` dosyasındaki aynı yön ve sıradaki karşılıklar üçüncü sütunda. Aynı ad için · kullanıldı. Purpur `ver/1.21.4` dalındaki `51aafbc` sürümünün `ServerGamePacketListenerImpl.java.patch` dosyası kitap ve varlık sorgusu gibi işlemlere örnek sağlıyor. Bu yama tüm Spigot sunucusunun kaynaklarını kapsamıyor.

Yerel şemada kayıt listesinin dışında üç ad daha var. Bunlar yukarıdaki toplama dahil edilmedi.

| Yön ve aşama | Kimlik | Şema adı | Sonuç |
|---|---|---|---|
| Sunucuya, handshake | `0xFE` | `legacy_server_list_ping` | Eski sunucu listesi sorgusu. Modern el sıkışma yolunda işleyici bulunamadı. |
| Sunucuya, config | `0x08` | `custom_report_details` | Yalnız ek şema kaydı. Bu yönde kayıt ve işleyici bulunamadı. |
| Sunucuya, config | `0x09` | `server_links` | Yalnız ek şema kaydı. Bu yönde kayıt ve işleyici bulunamadı. |

## Oyun davranışını etkileyen bulgular

1. [Komut işleyicisi](../pumpkin/src/net/extra_play.rs) imzalı komut zarfında metin uzunluğunu, imza sayısını, her imzanın 256 baytını ve son onay alanını okur. Argüman imzası yoksa eklenti iptali, komut değişikliği ve mevcut komut dağıtıcısı devrededir. İmzalı argüman içeren komutlar doğrulayıcı bulunmadığı için çalıştırılmaz. Güvenli sohbet için oturum anahtarı ve mesaj zinciri desteği gerekir.
2. Bohça seçimi oyuncu başına geçicidir. [Sağ tık](../pumpkin/src/net/container.rs) sırasında güncel bohça içeriği denetlenir. Seçim, eşya çıkarılana kadar içeriğin sırasını değiştirmez. Pencere değiştiğinde önceki seçim geçersiz olur.
3. Dört [hareket paketinde](../pumpkin-protocol/src/server/play/mod.rs) zemin ve yatay çarpışma bitleri ayrı saklanır. 2 değeri yatay çarpışmayı gösterir, oyuncuyu yerde saymaz. İki aşamadaki istemci ayarları artık parçacık tercihini de okur.
4. İstatistik isteği ve ilerleme ekranları için iki yön birlikte ele alınmalı. Örneğin `client_command` alıcısının varlığı `award_stats` yanıtı sağlamıyor.

## Paketler

Yollar `pumpkin/src/` altındadır. Türler [gelen](../pumpkin-protocol/src/server) ve [giden](../pumpkin-protocol/src/client) paket modüllerinde bulunur. [Bağlantı yönlendiricisi](../pumpkin/src/net/mod.rs) ile [oyuncu yönlendiricisi](../pumpkin/src/entity/player.rs) alıcıları seçer. Oyun davranışının önemli bir kısmı [play.rs](../pumpkin/src/net/packet/play.rs) içindedir. Giden paketlerde örnek bir kullanım noktası gösterildi.

### Sunucuya · handshake (1)

| Kimlik | Kayıt adı | Şema karşılığı | Durum | Kanıt veya sınır |
|---|---|---|---|---|
| `0x00` | `intention` | `set_protocol` | Bağlı | `SHandShake` · `net/mod.rs` |

### Sunucuya · status (2)

| Kimlik | Kayıt adı | Şema karşılığı | Durum | Kanıt veya sınır |
|---|---|---|---|---|
| `0x00` | `status_request` | `ping_start` | Bağlı | `SStatusRequest` · `net/mod.rs` |
| `0x01` | `ping_request` | `ping` | Bağlı | `SStatusPingRequest` · `net/mod.rs` |

### Sunucuya · login (5)

| Kimlik | Kayıt adı | Şema karşılığı | Durum | Kanıt veya sınır |
|---|---|---|---|---|
| `0x00` | `hello` | `login_start` | Bağlı | `SLoginStart` · `net/mod.rs` |
| `0x01` | `key` | `encryption_begin` | Bağlı | `SEncryptionResponse` · `net/mod.rs` |
| `0x02` | `custom_query_answer` | `login_plugin_response` | Bağlı | `Client::query_answer ve Velocity kimlik eşleştirmesi` · `net/session.rs` |
| `0x03` | `login_acknowledged` | · | Bağlı | `SLoginAcknowledged` · `net/mod.rs` |
| `0x04` | `cookie_response` | · | Bağlı | `Client::cookie_answer` · `net/session.rs` |

### Sunucuya · config (8)

| Kimlik | Kayıt adı | Şema karşılığı | Durum | Kanıt veya sınır |
|---|---|---|---|---|
| `0x00` | `client_information` | `settings` | Bağlı | Parçacık tercihi doğrulanır ve PlayerConfig içinde saklanır. |
| `0x01` | `cookie_response` | · | Bağlı | `Client::cookie_answer` · `net/session.rs` |
| `0x02` | `custom_payload` | · | Bağlı | `SessionMessage::Payload` · `net/session.rs` |
| `0x03` | `finish_configuration` | · | Bağlı | `SAcknowledgeFinishConfig` · `net/mod.rs` |
| `0x04` | `keep_alive` | · | Bağlı | Yapılandırma sırasında 64 bit kimlik gönderilir, yanıt eşleştirilir. |
| `0x05` | `pong` | · | Bağlı | Bekleyen yapılandırma sorgusunun kimliği doğrulanır. |
| `0x06` | `resource_pack` | `resource_pack_receive` | Bağlı | `SConfigResourcePack` · `net/mod.rs` |
| `0x07` | `select_known_packs` | · | Bağlı | SKnownPacks boş listeyi veya sunulan minecraft/core/1.21.4 kaydını kabul eder. |

### Sunucuya · play (62)

| Kimlik | Kayıt adı | Şema karşılığı | Durum | Kanıt veya sınır |
|---|---|---|---|---|
| `0x00` | `accept_teleportation` | `teleport_confirm` | Bağlı | `SConfirmTeleport` · `entity/player.rs` |
| `0x01` | `block_entity_tag_query` | `query_block_nbt` | Bağlı | `handle_block_entity_tag_query` · `net/world_admin.rs` — Seviye-2 yetki, sınır kontrolü ve `CTagQuery` yanıtı. |
| `0x02` | `bundle_item_selected` | `select_bundle_item` | Bağlı | handle_bundle_selection · net/extra_play.rs — Seçim pencereye bağlı ve kullanımda yeniden denetleniyor. |
| `0x03` | `change_difficulty` | `set_difficulty` | Bağlı | `handle_change_difficulty` · `net/world_admin.rs` — Kilit ve seviye-2 kontrolüyle zorluk güncelleme. |
| `0x04` | `chat_ack` | `message_acknowledgement` | Bağlı | `handle_chat_ack` · `net/chat.rs` — Onay ofsetini `LastSeenValidator` ile doğrular. |
| `0x05` | `chat_command` | · | Bağlı | `SChatCommand` · `entity/player.rs` |
| `0x06` | `chat_command_signed` | · | Bağlı | `handle_signed_command` · `net/extra_play.rs` — Onay zinciri ve RSA-SHA256 argüman imza doğrulaması. |
| `0x07` | `chat` | `chat_message` | Bağlı | `handle_chat_message` · `net/packet/play.rs` — Onay zinciri, RSA-SHA256 doğrulaması ve imzasızlarda `disguised_chat`. |
| `0x08` | `chat_session_update` | · | Bağlı | `handle_chat_session_update` · `net/chat.rs` — Mojang sertifika anahtarıyla RSA-SHA1 oturum doğrulaması ve yayını. |
| `0x09` | `chunk_batch_received` | · | Bağlı | `SChunkBatch` · `entity/player.rs` |
| `0x0A` | `client_command` | · | Bağlı | `handle_client_status` · `net/packet/play.rs` — Yeniden doğma ve `CAwardStats` istatistik yanıtı. |
| `0x0B` | `client_tick_end` | `tick_end` | Bağlı | `SClientTickEnd` · `entity/player.rs` |
| `0x0C` | `client_information` | `settings` | Bağlı | Parçacık tercihi doğrulanır ve PlayerConfig içinde saklanır. |
| `0x0D` | `command_suggestion` | `tab_complete` | Bağlı | `SCommandSuggestion` · `entity/player.rs` |
| `0x0E` | `configuration_acknowledged` | · | Bağlı | `Client::acknowledge_configuration` · `net/mod.rs` |
| `0x0F` | `container_button_click` | `enchant_item` | Bağlı | SMenuButton · entity/player.rs — Açık pencere, büyü seçeneği ve erişim denetimi. |
| `0x10` | `container_click` | `window_click` | Bağlı | handle_click_container · net/container.rs — Sunucu imleci, sürükleme, üretim, özel sonuç yuvaları ve iptal eşitlemesi. |
| `0x11` | `container_close` | `close_window` | Bağlı | finish_menu · net/packet/play.rs — Kimlik denetimi, imleç ve geçici girdilerin iadesi. |
| `0x12` | `container_slot_state_changed` | `set_slot_state` | Bağlı | menu_packet · net/menus.rs — Üretici menüsündeki boş yuvaların etkinlik durumu. |
| `0x13` | `cookie_response` | · | Bağlı | `Client::cookie_answer` · `net/session.rs` |
| `0x14` | `custom_payload` | · | Bağlı | `PlayerPluginMessageEvent` · `entity/player.rs` |
| `0x15` | `debug_sample_subscription` | · | Bağlı | `handle_debug_sample_subscription` · `net/world_admin.rs` — Seviye-2 yetkiyle tick örnekleme aboneliği. |
| `0x16` | `edit_book` | · | Bağlı | edit_book · net/menus.rs — Elde tutulan yazılabilir kitap, sayfa sınırları ve imza. |
| `0x17` | `entity_tag_query` | `query_entity_nbt` | Bağlı | `handle_entity_tag_query` · `net/world_admin.rs` — Seviye-2 yetkiyle varlık/oyuncu NBT yanıtı. |
| `0x18` | `interact` | `use_entity` | Bağlı | `SInteract` · `net/packet/play.rs` — Saldırı menzili, el/hedef doğrulaması ve izleyici kamerası bağlama. |
| `0x19` | `jigsaw_generate` | `generate_structure` | Bağlı | `handle_jigsaw_generate` · `net/world_admin.rs` — Seviye-2 + yaratıcı doğrulaması ve son blok geçişi. |
| `0x1A` | `keep_alive` | · | Bağlı | `SKeepAlive` · `entity/player.rs` |
| `0x1B` | `lock_difficulty` | · | Bağlı | `handle_lock_difficulty` · `net/world_admin.rs` — Seviye-2 yetkiyle zorluk kilidi ve yayını. |
| `0x1C` | `move_player_pos` | `position` | Bağlı | MovementFlags zemin ve yatay çarpışma bitlerini bağımsız saklar. |
| `0x1D` | `move_player_pos_rot` | `position_look` | Bağlı | MovementFlags zemin ve yatay çarpışma bitlerini bağımsız saklar. |
| `0x1E` | `move_player_rot` | `look` | Bağlı | MovementFlags zemin ve yatay çarpışma bitlerini bağımsız saklar. |
| `0x1F` | `move_player_status_only` | `flying` | Bağlı | MovementFlags zemin ve yatay çarpışma bitlerini bağımsız saklar. |
| `0x20` | `move_vehicle` | `vehicle_move` | Bağlı | `SVehicleMove` · `entity/riding.rs` — Adımlı çarpışma, zemin denetimi ve araç konumu düzeltmesi. |
| `0x21` | `paddle_boat` | `steer_boat` | Bağlı | `PlayerBoatPaddleEvent` · `entity/player.rs` |
| `0x22` | `pick_item_from_block` | · | Bağlı | handle_pick_item_from_block · net/packet/play.rs — Erişim ve envanter denetimi, yaratıcı modda spawner türü. |
| `0x23` | `pick_item_from_entity` | · | Bağlı | handle_pick_item_from_entity · net/packet/play.rs — Çerçeve içeriği, araçlar ve desteklenen varlıkların eşya karşılıkları. |
| `0x24` | `ping_request` | · | Bağlı | `SPlayPingRequest` · `entity/player.rs` |
| `0x25` | `place_recipe` | `craft_recipe_request` | Bağlı | place_recipe · net/recipes.rs — 2×2 ve 3×3 üretim, miktar denetimi ve eksik malzeme önizlemesi. |
| `0x26` | `player_abilities` | `abilities` | Bağlı | `SPlayerAbilities` · `entity/player.rs` |
| `0x27` | `player_action` | `block_dig` | Bağlı | `handle_player_action` · `net/packet/play.rs` — Oyun modu, sınır, kırılabilirlik, kazma süresi ve sıra onayı. |
| `0x28` | `player_command` | `entity_action` | Bağlı | `SPlayerCommand` · `net/packet/play.rs` — Eğilme, kamera çıkışı, koşma, süzülme ve at zıplaması. |
| `0x29` | `player_input` | · | Bağlı | `SPlayerInput` · `entity/player.rs` |
| `0x2A` | `player_loaded` | · | Bağlı | `SPlayerLoaded` · `entity/player.rs` |
| `0x2B` | `pong` | · | Bağlı | `handle_play_pong` · `net/world_admin.rs` — Bekleyen `CPlayPing` kimlik eşleştirmesi, RTT ve `PlayerPongEvent`. |
| `0x2C` | `recipe_book_change_settings` | `recipe_book` | Bağlı | send_recipe_settings · net/recipes.rs — Dört kitap için ayarlar oyuncu NBT verisine kaydediliyor. |
| `0x2D` | `recipe_book_seen_recipe` | `displayed_recipe` | Bağlı | mark_recipe_seen · net/recipes.rs — Bilinen ve görünür tariflerde ilk görüntüleme olayı ve kalıcılık. |
| `0x2E` | `rename_item` | `name_item` | Bağlı | renamed · net/menus.rs — Örs önizlemesi, özel ad ve seviye bedeli. |
| `0x2F` | `resource_pack` | `resource_pack_receive` | Bağlı | `Client::pack_status ve PlayerResourcePackStatusEvent` · `net/session.rs` |
| `0x30` | `seen_advancements` | `advancement_tab` | Bağlı | `handle_seen_advancements` · `net/progression.rs` — Açılan/kapanan ilerleme sekmesi oyuncu NBT kaydında saklanır. |
| `0x31` | `select_trade` | · | Bağlı | choose_trade · net/menus.rs — Sunucudaki teklif seçimi ve ödeme kontrolü. |
| `0x32` | `set_beacon` | `set_beacon_effect` | Bağlı | beacon · net/menus.rs — Piramit, ödeme ve etki seçimi denetimi. |
| `0x33` | `set_carried_item` | `held_item_slot` | Bağlı | `SSetHeldItem` · `entity/player.rs` |
| `0x34` | `set_command_block` | `update_command_block` | Bağlı | `handle_set_command_block` · `net/world_admin.rs` — Yetki/yaratıcı/sınır denetimi ve NBT eşitlemesi. |
| `0x35` | `set_command_minecart` | `update_command_block_minecart` | Bağlı | `handle_set_command_minecart` · `net/world_admin.rs` — Yetki/yaratıcı denetimi ve vagon metaverisi. |
| `0x36` | `set_creative_mode_slot` | `set_creative_slot` | Bağlı | `SSetCreativeSlot` · `entity/player.rs` |
| `0x37` | `set_jigsaw_block` | `update_jigsaw_block` | Bağlı | `handle_set_jigsaw_block` · `net/world_admin.rs` — Yetki/yaratıcı/sınır denetimi ve 1.21.4 öncelik alanları. |
| `0x38` | `set_structure_block` | `update_structure_block` | Bağlı | `handle_set_structure_block` · `net/world_admin.rs` — Yetki/yaratıcı/sınır denetimi, sıkı bayrak ve NBT eşitlemesi. |
| `0x39` | `sign_update` | `update_sign` | Bağlı | `SUpdateSign` · `entity/player.rs` |
| `0x3A` | `swing` | `arm_animation` | Bağlı | `SSwingArm` · `entity/player.rs` |
| `0x3B` | `teleport_to_entity` | `spectate` | Bağlı | `spectator_teleport` · `entity/sync.rs` — İzleyici hedef varlığa/oyuncuya boyutlar arası ışınlanma. |
| `0x3C` | `use_item_on` | `block_place` | Bağlı | handle_use_item_on · net/packet/play.rs — El, konum, erişim ve kullanılan yığının denetimi. |
| `0x3D` | `use_item` | · | Bağlı | handle_use_item · net/packet/play.rs — Elde tutulan eşya, yazılı kitap ve bekleme süresi. |

### İstemciye · status (2)

| Kimlik | Kayıt adı | Şema karşılığı | Durum | Kanıt veya sınır |
|---|---|---|---|---|
| `0x00` | `status_response` | `server_info` | Bağlı | `CStatusResponse` · `server/connection_cache.rs` |
| `0x01` | `pong_response` | `ping` | Bağlı | `CPingResponse` · `net/packet/status.rs` |

### İstemciye · login (6)

| Kimlik | Kayıt adı | Şema karşılığı | Durum | Kanıt veya sınır |
|---|---|---|---|---|
| `0x00` | `login_disconnect` | `disconnect` | Bağlı | `CLoginDisconnect` · `net/mod.rs` |
| `0x01` | `hello` | `encryption_begin` | Bağlı | `CEncryptionRequest` · `server/key_store.rs` |
| `0x02` | `login_finished` | `success` | Bağlı | `CLoginSuccess` · `net/packet/login.rs` |
| `0x03` | `login_compression` | `compress` | Bağlı | `CSetCompression` · `net/packet/login.rs` |
| `0x04` | `custom_query` | `login_plugin_request` | Bağlı | `CLoginPluginRequest` · `net/proxy/velocity.rs` |
| `0x05` | `cookie_request` | · | Bağlı | `SessionAction::RequestCookie` · `net/session.rs` |

### İstemciye · config (17)

| Kimlik | Kayıt adı | Şema karşılığı | Durum | Kanıt veya sınır |
|---|---|---|---|---|
| `0x00` | `cookie_request` | · | Bağlı | `SessionAction::RequestCookie` · `net/session.rs` |
| `0x01` | `custom_payload` | · | Bağlı | `CPluginMessage` · `server/connection_cache.rs` |
| `0x02` | `disconnect` | · | Bağlı | `CConfigDisconnect` · `net/mod.rs` |
| `0x03` | `finish_configuration` | · | Bağlı | `CFinishConfig` · `net/packet/config.rs` |
| `0x04` | `keep_alive` | · | Bağlı | Yapılandırma sırasında 64 bit kimlik gönderilir, yanıt eşleştirilir. |
| `0x05` | `ping` | · | Bağlı | 32 bit sorgu gönderilir ve yanıt süresi ölçülür. |
| `0x06` | `reset_chat` | · | Bağlı | `CResetChat` · `net/mod.rs` — Yeniden yapılandırma geçişinde istemci sohbet oturumunu sıfırlar. |
| `0x07` | `registry_data` | · | Bağlı | `CRegistryData` · `net/packet/config.rs` |
| `0x08` | `resource_pack_pop` | `remove_resource_pack` | Bağlı | `SessionAction::RemovePack` · `net/session.rs` |
| `0x09` | `resource_pack_push` | `add_resource_pack` | Bağlı | `CConfigAddResourcePack` · `net/packet/login.rs` |
| `0x0A` | `store_cookie` | · | Bağlı | `SessionAction::StoreCookie` · `net/session.rs` |
| `0x0B` | `transfer` | · | Bağlı | `SessionAction::Transfer` · `net/session.rs` |
| `0x0C` | `update_enabled_features` | `feature_flags` | Bağlı | CEnabledFeatures, minecraft:vanilla özelliğini bildirir. |
| `0x0D` | `update_tags` | `tags` | Bağlı | `CUpdateTags` · `net/packet/config.rs` |
| `0x0E` | `select_known_packs` | · | Bağlı | `CKnownPacks` · `net/packet/login.rs` |
| `0x0F` | `custom_report_details` | · | Bağlı | `SessionAction::ReportDetails` · `net/session.rs` |
| `0x10` | `server_links` | · | Bağlı | `CConfigServerLinks` · `net/packet/login.rs` |

### İstemciye · play (131)

| Kimlik | Kayıt adı | Şema karşılığı | Durum | Kanıt veya sınır |
|---|---|---|---|---|
| `0x00` | `bundle_delimiter` | · | Bağlı | `CBundleDelimiter` · `net/mod.rs` — Atomik doğma paketi grubu (`Client::spawn_bundle`). |
| `0x01` | `add_entity` | `spawn_entity` | Bağlı | `CSpawnEntity` · `entity/mod.rs` |
| `0x02` | `add_experience_orb` | `spawn_entity_experience_orb` | Bağlı | `CSpawnExperienceOrb` · `entity/experience_orb.rs` |
| `0x03` | `animate` | `animation` | Bağlı | `CEntityAnimation` · `net/packet/play.rs` |
| `0x04` | `award_stats` | `statistics` | Bağlı | `CAwardStats` · `net/progression.rs` — Oyuncu NBT kalıcı istatistik listesi ve istemci isteğine yanıt. |
| `0x05` | `block_changed_ack` | `acknowledge_player_digging` | Bağlı | `CAcknowledgeBlockChange` · `entity/player.rs` |
| `0x06` | `block_destruction` | `block_break_animation` | Bağlı | `CSetBlockDestroyStage` · `world/mod.rs` |
| `0x07` | `block_entity_data` | `tile_entity_data` | Bağlı | `CBlockEntityData` · `block/fixtures.rs` |
| `0x08` | `block_event` | `block_action` | Bağlı | `CBlockAction` · `block/fixtures.rs` |
| `0x09` | `block_update` | `block_change` | Bağlı | `CBlockUpdate` · `world/mod.rs` |
| `0x0A` | `boss_event` | `boss_bar` | Bağlı | `CBossEvent` · `world/bossbar.rs` |
| `0x0B` | `change_difficulty` | `difficulty` | Bağlı | CChangeDifficulty sunucunun sabit zorluk derecesini bildirir. |
| `0x0C` | `chunk_batch_finished` | · | Bağlı | `CChunkBatchEnd` · `entity/player.rs` |
| `0x0D` | `chunk_batch_start` | · | Bağlı | `CChunkBatchStart` · `entity/player.rs` |
| `0x0E` | `chunks_biomes` | `chunk_biomes` | Bağlı | `CChunksBiomes` · `net/world_admin.rs` — `World::set_chunk_biome` ile alt-chunk biyom yayını. |
| `0x0F` | `clear_titles` | · | Bağlı | `CClearTitle` · `command/commands/title.rs` |
| `0x10` | `command_suggestions` | `tab_complete` | Bağlı | `CCommandSuggestions` · `net/packet/play.rs` |
| `0x11` | `commands` | `declare_commands` | Bağlı | `CCommands` · `command/client_suggestions.rs` — Tüm argüman kimlikleri, yönlendirme ve güvenli hata dönüşü. |
| `0x12` | `container_close` | `close_window` | Bağlı | `CCloseContainer` · `net/container.rs` |
| `0x13` | `container_set_content` | `window_items` | Bağlı | `CSetContainerContent` · `net/container.rs` |
| `0x14` | `container_set_data` | `craft_progress_bar` | Bağlı | `CSetContainerProperty` · `entity/enchanting.rs` |
| `0x15` | `container_set_slot` | `set_slot` | Bağlı | `CSetContainerSlot` · `entity/use_item.rs` |
| `0x16` | `cookie_request` | · | Bağlı | `SessionAction::RequestCookie` · `net/session.rs` |
| `0x17` | `cooldown` | `set_cooldown` | Bağlı | CCooldown · net/menus.rs — Yumurta ve ateş topu için sunucu ve istemci süreleri. |
| `0x18` | `custom_chat_completions` | `chat_suggestions` | Bağlı | `CCustomChatCompletions` · `entity/player.rs` — Ekleme, kaldırma, atama ve girişte tekrar gönderim. |
| `0x19` | `custom_payload` | · | Bağlı | `SessionAction::Payload` · `net/session.rs` |
| `0x1A` | `damage_event` | · | Bağlı | `CDamageEvent` · `entity/living.rs` |
| `0x1B` | `debug_sample` | · | Bağlı | `CDebugSample` · `server/ticker.rs` — Abone yetkili oyunculara tick süresi nanosaniye örneği. |
| `0x1C` | `delete_chat` | `hide_message` | Bağlı | `CDeleteChat` · `net/chat.rs` — Önbellek indeksi veya tam imzayla sohbet mesajı gizleme. |
| `0x1D` | `disconnect` | `kick_disconnect` | Bağlı | `CPlayDisconnect` · `entity/player.rs` |
| `0x1E` | `disguised_chat` | `profileless_chat` | Bağlı | `CDisguisedChatMessage` · `entity/player.rs` |
| `0x1F` | `entity_event` | `entity_status` | Bağlı | `CEntityStatus` · `world/mod.rs` |
| `0x20` | `entity_position_sync` | `sync_entity_position` | Bağlı | `CPositionSync` · `entity/sync.rs` — Doğma paketi grubunda tam konum, hız ve yön eşitlemesi. |
| `0x21` | `explode` | `explosion` | Bağlı | `CExplosion` · `world/mod.rs` |
| `0x22` | `forget_level_chunk` | `unload_chunk` | Bağlı | `CUnloadChunk` · `entity/player.rs` |
| `0x23` | `game_event` | `game_state_change` | Bağlı | `CGameEvent` · `entity/player.rs` |
| `0x24` | `horse_screen_open` | `open_horse_window` | Bağlı | `CHorseScreen` · `entity/riding.rs` |
| `0x25` | `hurt_animation` | · | Bağlı | `CHurtAnimation` · `entity/living.rs` |
| `0x26` | `initialize_border` | `initialize_world_border` | Bağlı | `CInitializeWorldBorder` · `world/border.rs` |
| `0x27` | `keep_alive` | · | Bağlı | `CKeepAlive` · `entity/player.rs` |
| `0x28` | `level_chunk_with_light` | `map_chunk` | Bağlı | `CChunkData` · `entity/player.rs` — Alt-chunk biyomları, blok varlıkları ve gökyüzü/blok ışık bölümleri. |
| `0x29` | `level_event` | `world_event` | Bağlı | `CWorldEvent` · `block/fixtures.rs` |
| `0x2A` | `level_particles` | `world_particles` | Bağlı | `CParticle` · `entity/player.rs` |
| `0x2B` | `light_update` | `update_light` | Bağlı | `CLightUpdate` · `world/mod.rs` — Parlaklık değişiminde ve `World::send_light_update` çağrısında ışık güncellemesi. |
| `0x2C` | `login` | · | Bağlı | `CLogin` · `world/mod.rs` |
| `0x2D` | `map_item_data` | `map` | Bağlı | `CMapPixels` · `entity/maps.rs` — Çoklu işaretçi listesi, ad bileşeni ve isteğe bağlı kısmi/tam renk yaması. |
| `0x2E` | `merchant_offers` | `trade_list` | Bağlı | COffers · net/menus.rs — Köylü ve gezgin tüccar için iki örnek teklif, menü başına kullanım sayısı. |
| `0x2F` | `move_entity_pos` | `rel_entity_move` | Bağlı | `CUpdateEntityPos` · `net/packet/play.rs` |
| `0x30` | `move_entity_pos_rot` | `entity_move_look` | Bağlı | `CUpdateEntityPosRot` · `net/packet/play.rs` |
| `0x31` | `move_minecart_along_track` | `move_minecart` | Bağlı | `CMinecartSteps` · `entity/riding.rs` — `minecart_improvements` etkinken ray adım eşitlemesi. |
| `0x32` | `move_entity_rot` | `entity_look` | Bağlı | `CUpdateEntityRot` · `entity/mod.rs` |
| `0x33` | `move_vehicle` | `vehicle_move` | Bağlı | `CVehicleCorrection` · `entity/riding.rs` — Geçersiz hareket, iptal ve at zıplamasında araç düzeltmesi. |
| `0x34` | `open_book` | · | Bağlı | CBook · net/packet/play.rs — Yazılı kitabı ilgili elde açar. |
| `0x35` | `open_screen` | `open_window` | Bağlı | `COpenScreen` · `net/container.rs` |
| `0x36` | `open_sign_editor` | `open_sign_entity` | Bağlı | `COpenSignEditor` · `net/packet/play.rs` |
| `0x37` | `ping` | · | Bağlı | `CPlayPing` · `net/world_admin.rs` — `Player::send_play_ping` ve girişte RTT eşleştirme sorgusu. |
| `0x38` | `pong_response` | `ping_response` | Bağlı | `CPingResponse` · `net/packet/play.rs` |
| `0x39` | `place_ghost_recipe` | `craft_recipe_response` | Bağlı | CGhost · net/recipes.rs — Yerleştirilemeyen tarifin önizlemesi. |
| `0x3A` | `player_abilities` | `abilities` | Bağlı | `CPlayerAbilities` · `entity/player.rs` |
| `0x3B` | `player_chat` | · | Bağlı | `CPlayerChatMessage` · `net/chat.rs` — Alıcı başına imza önbelleği ve önceki mesaj zinciri paketlemesi. |
| `0x3C` | `player_combat_end` | `end_combat_event` | Bağlı | `CCombatEnd` · `entity/sync.rs` — Zaman aşımı, ölüm ve dünya değişiminde savaş bitişi. |
| `0x3D` | `player_combat_enter` | `enter_combat_event` | Bağlı | `CCombatEnter` · `entity/sync.rs` — Saldırı ve savaş hasarında savaş başlangıcı. |
| `0x3E` | `player_combat_kill` | `death_combat_event` | Bağlı | `CCombatDeath` · `entity/player.rs` |
| `0x3F` | `player_info_remove` | `player_remove` | Bağlı | `CRemovePlayerInfo` · `world/mod.rs` |
| `0x40` | `player_info_update` | `player_info` | Bağlı | `CPlayerInfoUpdate` · `world/mod.rs` — 8 eylem biti (`AddPlayer`, `InitializeChat`, oyun modu, liste, gecikme, ad, sıra, şapka). |
| `0x41` | `player_look_at` | `face_player` | Bağlı | `CLookAt` · `entity/sync.rs` — İzleyici kamerası hedef varlığa odaklanırken bakış hizalama. |
| `0x42` | `player_position` | `position` | Bağlı | `CPlayerPosition` · `entity/player.rs` |
| `0x43` | `player_rotation` | · | Bağlı | `CPlayerRotation` · `entity/sync.rs` — İzleyici kamerası sıfırlanırken oyuncu yönü eşitlemesi. |
| `0x44` | `recipe_book_add` | · | Bağlı | CRecipes · net/recipes.rs — Girişte üretim kataloğu ve görünürlük değişikliği. |
| `0x45` | `recipe_book_remove` | · | Bağlı | CForgetRecipe · net/recipes.rs — Rust eklentilerinde Player::set_recipe_visible ile kaldırma. |
| `0x46` | `recipe_book_settings` | · | Bağlı | CBookSettings · net/recipes.rs — Girişte ve ayar değişikliğinde sekiz bayrak. |
| `0x47` | `remove_entities` | `entity_destroy` | Bağlı | `CRemoveEntities` · `world/mod.rs` |
| `0x48` | `remove_mob_effect` | `remove_entity_effect` | Bağlı | `CRemoveMobEffect` · `entity/potions.rs` |
| `0x49` | `reset_score` | · | Bağlı | `CResetScore` · `world/scoreboard.rs` — `Scoreboard::reset_score` ile skor silme ve yayınlama. |
| `0x4A` | `resource_pack_pop` | `remove_resource_pack` | Bağlı | `SessionAction::RemovePack` · `net/session.rs` |
| `0x4B` | `resource_pack_push` | `add_resource_pack` | Bağlı | `Client::push_play_pack` · `net/session.rs` |
| `0x4C` | `respawn` | · | Bağlı | `CRespawn` · `entity/player.rs` |
| `0x4D` | `rotate_head` | `entity_head_rotation` | Bağlı | `CHeadRot` · `entity/mod.rs` |
| `0x4E` | `section_blocks_update` | `multi_block_change` | Bağlı | `CMultiBlockUpdate` · `world/mod.rs` |
| `0x4F` | `select_advancements_tab` | `select_advancement_tab` | Bağlı | `CSelectAdvancementsTab` · `net/progression.rs` — Sekme seçimi ve girişte kayıtlı sekmenin geri yüklenmesi. |
| `0x50` | `server_data` | · | Bağlı | `CServerData` · `server/mod.rs` — Girişte MOTD metin bileşeni ve ham PNG sunucu simgesi. |
| `0x51` | `set_action_bar_text` | `action_bar` | Bağlı | `CActionBar` · `entity/player.rs` |
| `0x52` | `set_border_center` | `world_border_center` | Bağlı | `CSetBorderCenter` · `world/border.rs` |
| `0x53` | `set_border_lerp_size` | `world_border_lerp_size` | Bağlı | `CSetBorderLerpSize` · `world/border.rs` |
| `0x54` | `set_border_size` | `world_border_size` | Bağlı | `CSetBorderSize` · `world/border.rs` |
| `0x55` | `set_border_warning_delay` | `world_border_warning_delay` | Bağlı | `CSetBorderWarningDelay` · `world/border.rs` |
| `0x56` | `set_border_warning_distance` | `world_border_warning_reach` | Bağlı | `CSetBorderWarningDistance` · `world/border.rs` |
| `0x57` | `set_camera` | `camera` | Bağlı | `CCamera` · `entity/sync.rs` — İzleyici kamerası bağlama, takip ve hedef kaybında sıfırlama. |
| `0x58` | `set_chunk_cache_center` | `update_view_position` | Bağlı | `CCenterChunk` · `world/chunker.rs` |
| `0x59` | `set_chunk_cache_radius` | `update_view_distance` | Bağlı | CChunkRadius girişte ve etkin izleme mesafesi değiştiğinde gönderilir. |
| `0x5A` | `set_cursor_item` | · | Bağlı | CCursor · net/menus.rs — Tıklama ve iptal sonrası sunucu imleci. |
| `0x5B` | `set_default_spawn_position` | `spawn_position` | Bağlı | CSpawnPosition dünya doğma noktasını ve açısını iletir. |
| `0x5C` | `set_display_objective` | `scoreboard_display_objective` | Bağlı | `CDisplayObjective` · `world/scoreboard.rs` |
| `0x5D` | `set_entity_data` | `entity_metadata` | Bağlı | `CSetEntityMetadata` · `entity/mod.rs` |
| `0x5E` | `set_entity_link` | `attach_entity` | Bağlı | `CEntityLink` · `entity/sync.rs` — Hayvan kayışı bağlama, çözme ve doğma grubu eşitlemesi. |
| `0x5F` | `set_entity_motion` | `entity_velocity` | Bağlı | `CEntityVelocity` · `entity/combat.rs` |
| `0x60` | `set_equipment` | `entity_equipment` | Bağlı | `CSetEquipment` · `entity/living.rs` |
| `0x61` | `set_experience` | `experience` | Bağlı | `CSetExperience` · `entity/player.rs` |
| `0x62` | `set_health` | `update_health` | Bağlı | `CSetHealth` · `entity/player.rs` |
| `0x63` | `set_held_slot` | `held_item_slot` | Bağlı | `CSetHeldItem` · `entity/player.rs` |
| `0x64` | `set_objective` | `scoreboard_objective` | Bağlı | `CUpdateObjectives` · `world/scoreboard.rs` |
| `0x65` | `set_passengers` | · | Bağlı | `CPassengers` · `entity/riding.rs` |
| `0x66` | `set_player_inventory` | · | Bağlı | CInventorySlot · net/menus.rs — Kitap ve eşya seçiminde ham envanter indeksi. |
| `0x67` | `set_player_team` | `teams` | Bağlı | `CSetPlayerTeam` · `world/scoreboard.rs` — 5 takım kipinin tamamı, üye yönetimi ve giriş senkronizasyonu. |
| `0x68` | `set_score` | `scoreboard_score` | Bağlı | `CUpdateScore` · `world/scoreboard.rs` |
| `0x69` | `set_simulation_distance` | `simulation_distance` | Bağlı | CSimulationDistance sunucu ayarını bildirir. |
| `0x6A` | `set_subtitle_text` | `set_title_subtitle` | Bağlı | `CSubtitle` · `entity/player.rs` |
| `0x6B` | `set_time` | `update_time` | Bağlı | `CUpdateTime` · `entity/player.rs` |
| `0x6C` | `set_title_text` | · | Bağlı | `CTitleText` · `entity/player.rs` |
| `0x6D` | `set_titles_animation` | `set_title_time` | Bağlı | `CSetTitleAnimation` · `command/commands/title.rs` — `/title <targets> times <fadeIn> <stay> <fadeOut>` ve oyuncu yardımcısı. |
| `0x6E` | `sound_entity` | `entity_sound_effect` | Bağlı | `CEntitySoundEffect` · `entity/mod.rs` — İzlenen varlık sesleri (`Entity::play_sound`). |
| `0x6F` | `sound` | `sound_effect` | Bağlı | `CSoundEffect` · `entity/player.rs` |
| `0x70` | `start_configuration` | · | Bağlı | `Client::start_configuration` · `net/mod.rs` |
| `0x71` | `stop_sound` | · | Bağlı | `CStopSound` · `entity/player.rs` |
| `0x72` | `store_cookie` | · | Bağlı | `SessionAction::StoreCookie` · `net/session.rs` |
| `0x73` | `system_chat` | · | Bağlı | `CSystemChatMessage` · `entity/player.rs` |
| `0x74` | `tab_list` | `playerlist_header` | Bağlı | `CTabList` · `world/mod.rs` — Dünya/oyuncu TAB üst-alt bilgisi ve girişte tekrar gönderim. |
| `0x75` | `tag_query` | `nbt_query_response` | Bağlı | `CTagQuery` · `net/world_admin.rs` — İşlem kimliği eşleşmeli blok/varlık NBT yanıtı. |
| `0x76` | `take_item_entity` | `collect` | Bağlı | `CTakeItemEntity` · `entity/item.rs` |
| `0x77` | `teleport_entity` | `entity_teleport` | Bağlı | `CTeleportEntity` · `entity/mod.rs` |
| `0x78` | `ticking_state` | `set_ticking_state` | Bağlı | `CTickingState` · `server/mod.rs` — Girişte ve tick hızı/dondurma değişiminde durum eşitlemesi. |
| `0x79` | `ticking_step` | `step_tick` | Bağlı | `CTickingStep` · `server/mod.rs` — Adım sayısı yayını ve dondurulmuş tick adımlama. |
| `0x7A` | `transfer` | · | Bağlı | `CTransfer` · `command/commands/transfer.rs` |
| `0x7B` | `update_advancements` | `advancements` | Bağlı | `CUpdateAdvancements` · `net/progression.rs` — Kök ilerleme, kalıcı ilerleme durumu ve verme/geri alma yolları. |
| `0x7C` | `update_attributes` | `entity_update_attributes` | Bağlı | `CAttributes` · `entity/sync.rs` — Varlık `max_health` ve oyuncu etkileşim/can nitelikleri. |
| `0x7D` | `update_mob_effect` | `entity_effect` | Bağlı | `CUpdateMobEffect` · `entity/player.rs` |
| `0x7E` | `update_recipes` | `declare_recipes` | Bağlı | CRecipeInputs · net/recipes.rs — Dört pişirme türünün malzemeleri. Taş kesici listesi boş. |
| `0x7F` | `update_tags` | `tags` | Bağlı | `CPlayUpdateTags` · `net/world_admin.rs` — `Player::send_play_tags` ile play aşamasında etiket yenileme. |
| `0x80` | `projectile_power` | `set_projectile_power` | Bağlı | `CProjectilePower` · `entity/sync.rs` — Küçük ateş topu doğma grubunda ivme bildirimi. |
| `0x81` | `custom_report_details` | · | Bağlı | `SessionAction::ReportDetails` · `net/session.rs` |
| `0x82` | `server_links` | · | Bağlı | `Client::send_play_links` · `net/packet/login.rs` |
