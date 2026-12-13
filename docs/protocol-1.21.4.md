# Minecraft Java 1.21.4 paket denetimi

Pumpkin çatalı • Protokol 769 • 13 Aralık 2026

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
| Sunucuya | login | 3 | 2 | 0 | 5 |
| Sunucuya | config | 6 | 2 | 0 | 8 |
| Sunucuya | play | 21 | 20 | 21 | 62 |
| İstemciye | status | 2 | 0 | 0 | 2 |
| İstemciye | login | 5 | 1 | 0 | 6 |
| İstemciye | config | 11 | 3 | 3 | 17 |
| İstemciye | play | 77 | 11 | 43 | 131 |
| **Toplam** | Tümü | 128 | 39 | 67 | 234 |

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
2. Bohça seçimi oyuncu başına geçicidir. [Sağ tık](../pumpkin/src/net/container.rs) sırasında güncel bohça içeriği denetlenir. Seçim, eşya çıkarılana kadar içeriğin sırasını değiştirmez. Başka bir pencere açılırsa aynı yuva numarası için eski seçim kalabilir.
3. Dört [hareket paketinde](../pumpkin-protocol/src/server/play/mod.rs) zemin ve yatay çarpışma bitleri ayrı saklanır. 2 değeri yatay çarpışmayı gösterir, oyuncuyu yerde saymaz. İki aşamadaki istemci ayarları artık parçacık tercihini de okur.
4. İstatistik isteği, ticaret, tarif yerleştirme ve ilerleme ekranları için iki yön birlikte ele alınmalı. Örneğin `client_command` alıcısının varlığı `award_stats` yanıtı sağlamıyor.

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
| `0x02` | `custom_query_answer` | `login_plugin_response` | Kısmi | `SLoginPluginResponse` · `net/mod.rs` — Velocity ile sınırlı. |
| `0x03` | `login_acknowledged` | · | Bağlı | `SLoginAcknowledged` · `net/mod.rs` |
| `0x04` | `cookie_response` | · | Kısmi | `SLoginCookieResponse` · `net/mod.rs` — Yalnız anahtar ve uzunluk kayda geçiyor. |

### Sunucuya · config (8)

| Kimlik | Kayıt adı | Şema karşılığı | Durum | Kanıt veya sınır |
|---|---|---|---|---|
| `0x00` | `client_information` | `settings` | Bağlı | Parçacık tercihi doğrulanır ve PlayerConfig içinde saklanır. |
| `0x01` | `cookie_response` | · | Kısmi | `SConfigCookieResponse` · `net/mod.rs` — Yalnız anahtar ve uzunluk kayda geçiyor. |
| `0x02` | `custom_payload` | · | Kısmi | `SPluginMessage` · `net/mod.rs` — Yalnız istemci markası işleniyor. |
| `0x03` | `finish_configuration` | · | Bağlı | `SAcknowledgeFinishConfig` · `net/mod.rs` |
| `0x04` | `keep_alive` | · | Bağlı | Yapılandırma sırasında 64 bit kimlik gönderilir, yanıt eşleştirilir. |
| `0x05` | `pong` | · | Bağlı | Bekleyen yapılandırma sorgusunun kimliği doğrulanır. |
| `0x06` | `resource_pack` | `resource_pack_receive` | Bağlı | `SConfigResourcePack` · `net/mod.rs` |
| `0x07` | `select_known_packs` | · | Bağlı | SKnownPacks boş listeyi veya sunulan minecraft/core/1.21.4 kaydını kabul eder. |

### Sunucuya · play (62)

| Kimlik | Kayıt adı | Şema karşılığı | Durum | Kanıt veya sınır |
|---|---|---|---|---|
| `0x00` | `accept_teleportation` | `teleport_confirm` | Bağlı | `SConfirmTeleport` · `entity/player.rs` |
| `0x01` | `block_entity_tag_query` | `query_block_nbt` | Eksik | İşleyici yok |
| `0x02` | `bundle_item_selected` | `select_bundle_item` | Kısmi | `handle_bundle_selection` · `net/extra_play.rs` — Yuva ve sıra denetleniyor. Seçim sağ tıkla bir kez kullanılıyor, açık pencereye bağlı tutulmuyor. |
| `0x03` | `change_difficulty` | `set_difficulty` | Eksik | İşleyici yok |
| `0x04` | `chat_ack` | `message_acknowledgement` | Eksik | İşleyici yok |
| `0x05` | `chat_command` | · | Bağlı | `SChatCommand` · `entity/player.rs` |
| `0x06` | `chat_command_signed` | · | Kısmi | `handle_signed_command` · `net/extra_play.rs` — Zarf doğrulanıyor. İmzasız argüman listesi normal komut yoluna giriyor. İmzalı argümanlar doğrulanamadığı için reddediliyor. |
| `0x07` | `chat` | `chat_message` | Kısmi | `SChatMessage` · `entity/player.rs` — Metin süzülüyor, güvenli sohbet zinciri doğrulanmıyor. |
| `0x08` | `chat_session_update` | · | Eksik | İşleyici yok |
| `0x09` | `chunk_batch_received` | · | Bağlı | `SChunkBatch` · `entity/player.rs` |
| `0x0A` | `client_command` | · | Kısmi | `SClientCommand` · `entity/player.rs` — Yeniden doğma çalışıyor. İstatistik isteği yalnız günlük kaydı üretiyor. |
| `0x0B` | `client_tick_end` | `tick_end` | Bağlı | `SClientTickEnd` · `entity/player.rs` |
| `0x0C` | `client_information` | `settings` | Bağlı | Parçacık tercihi doğrulanır ve PlayerConfig içinde saklanır. |
| `0x0D` | `command_suggestion` | `tab_complete` | Bağlı | `SCommandSuggestion` · `entity/player.rs` |
| `0x0E` | `configuration_acknowledged` | · | Eksik | İşleyici yok |
| `0x0F` | `container_button_click` | `enchant_item` | Kısmi | `SMenuButton` · `entity/player.rs` — Yalnız büyü masası. |
| `0x10` | `container_click` | `window_click` | Kısmi | `SClickContainer` · `entity/player.rs` — Menü ve yuva işlemleri var. Sürükleme ve özel menüler için tam uyum doğrulanmadı. |
| `0x11` | `container_close` | `close_window` | Kısmi | `SCloseContainer` · `entity/player.rs` — Pencere kimliği denetlenmeden kapatılıyor. |
| `0x12` | `container_slot_state_changed` | `set_slot_state` | Eksik | İşleyici yok |
| `0x13` | `cookie_response` | · | Kısmi | `SCookieResponse` · `entity/player.rs` — Yalnız anahtar ve uzunluk kayda geçiyor. |
| `0x14` | `custom_payload` | · | Bağlı | `PlayerPluginMessageEvent` · `entity/player.rs` |
| `0x15` | `debug_sample_subscription` | · | Eksik | İşleyici yok |
| `0x16` | `edit_book` | · | Eksik | İşleyici yok |
| `0x17` | `entity_tag_query` | `query_entity_nbt` | Eksik | İşleyici yok |
| `0x18` | `interact` | `use_entity` | Kısmi | `SInteract` · `entity/player.rs` — Saldırı ve etkileşim yolları var, izleyici kamerası eksik. |
| `0x19` | `jigsaw_generate` | `generate_structure` | Eksik | İşleyici yok |
| `0x1A` | `keep_alive` | · | Bağlı | `SKeepAlive` · `entity/player.rs` |
| `0x1B` | `lock_difficulty` | · | Eksik | İşleyici yok |
| `0x1C` | `move_player_pos` | `position` | Bağlı | MovementFlags zemin ve yatay çarpışma bitlerini bağımsız saklar. |
| `0x1D` | `move_player_pos_rot` | `position_look` | Bağlı | MovementFlags zemin ve yatay çarpışma bitlerini bağımsız saklar. |
| `0x1E` | `move_player_rot` | `look` | Bağlı | MovementFlags zemin ve yatay çarpışma bitlerini bağımsız saklar. |
| `0x1F` | `move_player_status_only` | `flying` | Bağlı | MovementFlags zemin ve yatay çarpışma bitlerini bağımsız saklar. |
| `0x20` | `move_vehicle` | `vehicle_move` | Kısmi | `SVehicleMove` · `entity/player.rs` — Tekneler ve eyerli at türleriyle sınırlı. |
| `0x21` | `paddle_boat` | `steer_boat` | Bağlı | `PlayerBoatPaddleEvent` · `entity/player.rs` |
| `0x22` | `pick_item_from_block` | · | Kısmi | `SPickItemFromBlock` · `entity/player.rs` — Blok türü seçiliyor, bileşen kopyalama eksik. |
| `0x23` | `pick_item_from_entity` | · | Kısmi | `SPickItemFromEntity` · `entity/player.rs` — Yaratıcı modda tekne, sal ve doğurma yumurtası eşlemesi. |
| `0x24` | `ping_request` | · | Bağlı | `SPlayPingRequest` · `entity/player.rs` |
| `0x25` | `place_recipe` | `craft_recipe_request` | Eksik | İşleyici yok |
| `0x26` | `player_abilities` | `abilities` | Bağlı | `SPlayerAbilities` · `entity/player.rs` |
| `0x27` | `player_action` | `block_dig` | Kısmi | `SPlayerAction` · `entity/player.rs` — Kazma ve eşya işlemleri var. Kazma doğrulamasında açık işler bulunuyor. |
| `0x28` | `player_command` | `entity_action` | Kısmi | `SPlayerCommand` · `entity/player.rs` — Eğilme, koşma ve süzülme var, at zıplaması boş. |
| `0x29` | `player_input` | · | Bağlı | `SPlayerInput` · `entity/player.rs` |
| `0x2A` | `player_loaded` | · | Bağlı | `SPlayerLoaded` · `entity/player.rs` |
| `0x2B` | `pong` | · | Kısmi | `PlayerPongEvent` · `entity/player.rs` — PlayerPongEvent yayımlanıyor, bekleyen istekle eşleşme yok. |
| `0x2C` | `recipe_book_change_settings` | `recipe_book` | Kısmi | `PlayerRecipeBookSettingsChangeEvent` · `entity/player.rs` — Dört kitap için oturum ayarı tutuluyor. Kalıcı kayıt yok. |
| `0x2D` | `recipe_book_seen_recipe` | `displayed_recipe` | Kısmi | `RecipeBookSeenEvent` · `entity/player.rs` — RecipeBookSeenEvent yayımlanıyor, ilerleme saklanmıyor. |
| `0x2E` | `rename_item` | `name_item` | Eksik | İşleyici yok |
| `0x2F` | `resource_pack` | `resource_pack_receive` | Kısmi | `PlayerResourcePackStatusEvent` · `entity/player.rs` — Durum ve UUID olaya aktarılıyor, paket takibi yok. |
| `0x30` | `seen_advancements` | `advancement_tab` | Eksik | İşleyici yok |
| `0x31` | `select_trade` | · | Eksik | İşleyici yok |
| `0x32` | `set_beacon` | `set_beacon_effect` | Eksik | İşleyici yok |
| `0x33` | `set_carried_item` | `held_item_slot` | Bağlı | `SSetHeldItem` · `entity/player.rs` |
| `0x34` | `set_command_block` | `update_command_block` | Eksik | İşleyici yok |
| `0x35` | `set_command_minecart` | `update_command_block_minecart` | Eksik | İşleyici yok |
| `0x36` | `set_creative_mode_slot` | `set_creative_slot` | Bağlı | `SSetCreativeSlot` · `entity/player.rs` |
| `0x37` | `set_jigsaw_block` | `update_jigsaw_block` | Eksik | İşleyici yok |
| `0x38` | `set_structure_block` | `update_structure_block` | Eksik | İşleyici yok |
| `0x39` | `sign_update` | `update_sign` | Bağlı | `SUpdateSign` · `entity/player.rs` |
| `0x3A` | `swing` | `arm_animation` | Bağlı | `SSwingArm` · `entity/player.rs` |
| `0x3B` | `teleport_to_entity` | `spectate` | Eksik | İşleyici yok |
| `0x3C` | `use_item_on` | `block_place` | Kısmi | `SUseItemOn` · `entity/player.rs` — Bazı yerleştirme ve güncelleme yolları eksik. |
| `0x3D` | `use_item` | · | Kısmi | `SUseItem` · `entity/player.rs` — Desteklenen eşyalar için özel işlem var. |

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
| `0x05` | `cookie_request` | · | Kısmi | `CLoginCookieRequest` — Tür tanımlı, bu aşamada gönderim çağrısı bulunamadı. |

### İstemciye · config (17)

| Kimlik | Kayıt adı | Şema karşılığı | Durum | Kanıt veya sınır |
|---|---|---|---|---|
| `0x00` | `cookie_request` | · | Kısmi | `CCookieRequest` — Tür tanımlı, bu aşamada gönderim çağrısı bulunamadı. |
| `0x01` | `custom_payload` | · | Bağlı | `CPluginMessage` · `server/connection_cache.rs` |
| `0x02` | `disconnect` | · | Bağlı | `CConfigDisconnect` · `net/mod.rs` |
| `0x03` | `finish_configuration` | · | Bağlı | `CFinishConfig` · `net/packet/config.rs` |
| `0x04` | `keep_alive` | · | Bağlı | Yapılandırma sırasında 64 bit kimlik gönderilir, yanıt eşleştirilir. |
| `0x05` | `ping` | · | Bağlı | 32 bit sorgu gönderilir ve yanıt süresi ölçülür. |
| `0x06` | `reset_chat` | · | Eksik | Gönderim bulunamadı |
| `0x07` | `registry_data` | · | Bağlı | `CRegistryData` · `net/packet/config.rs` |
| `0x08` | `resource_pack_pop` | `remove_resource_pack` | Eksik | Gönderim bulunamadı |
| `0x09` | `resource_pack_push` | `add_resource_pack` | Bağlı | `CConfigAddResourcePack` · `net/packet/login.rs` |
| `0x0A` | `store_cookie` | · | Kısmi | `CStoreCookie` — Tür tanımlı, bu aşamada gönderim çağrısı bulunamadı. |
| `0x0B` | `transfer` | · | Kısmi | `CTransfer` — Tür tanımlı, bu aşamada gönderim çağrısı bulunamadı. |
| `0x0C` | `update_enabled_features` | `feature_flags` | Bağlı | CEnabledFeatures, minecraft:vanilla özelliğini bildirir. |
| `0x0D` | `update_tags` | `tags` | Bağlı | `CUpdateTags` · `net/packet/config.rs` |
| `0x0E` | `select_known_packs` | · | Bağlı | `CKnownPacks` · `net/packet/login.rs` |
| `0x0F` | `custom_report_details` | · | Eksik | Gönderim bulunamadı |
| `0x10` | `server_links` | · | Bağlı | `CConfigServerLinks` · `net/packet/login.rs` |

### İstemciye · play (131)

| Kimlik | Kayıt adı | Şema karşılığı | Durum | Kanıt veya sınır |
|---|---|---|---|---|
| `0x00` | `bundle_delimiter` | · | Eksik | Gönderim bulunamadı |
| `0x01` | `add_entity` | `spawn_entity` | Bağlı | `CSpawnEntity` · `entity/mod.rs` |
| `0x02` | `add_experience_orb` | `spawn_entity_experience_orb` | Bağlı | `CSpawnExperienceOrb` · `entity/experience_orb.rs` |
| `0x03` | `animate` | `animation` | Bağlı | `CEntityAnimation` · `net/packet/play.rs` |
| `0x04` | `award_stats` | `statistics` | Eksik | Gönderim bulunamadı |
| `0x05` | `block_changed_ack` | `acknowledge_player_digging` | Bağlı | `CAcknowledgeBlockChange` · `entity/player.rs` |
| `0x06` | `block_destruction` | `block_break_animation` | Bağlı | `CSetBlockDestroyStage` · `world/mod.rs` |
| `0x07` | `block_entity_data` | `tile_entity_data` | Bağlı | `CBlockEntityData` · `block/fixtures.rs` |
| `0x08` | `block_event` | `block_action` | Bağlı | `CBlockAction` · `block/fixtures.rs` |
| `0x09` | `block_update` | `block_change` | Bağlı | `CBlockUpdate` · `world/mod.rs` |
| `0x0A` | `boss_event` | `boss_bar` | Bağlı | `CBossEvent` · `world/bossbar.rs` |
| `0x0B` | `change_difficulty` | `difficulty` | Bağlı | CChangeDifficulty sunucunun sabit zorluk derecesini bildirir. |
| `0x0C` | `chunk_batch_finished` | · | Bağlı | `CChunkBatchEnd` · `entity/player.rs` |
| `0x0D` | `chunk_batch_start` | · | Bağlı | `CChunkBatchStart` · `entity/player.rs` |
| `0x0E` | `chunks_biomes` | `chunk_biomes` | Eksik | Gönderim bulunamadı |
| `0x0F` | `clear_titles` | · | Bağlı | `CClearTitle` · `command/commands/title.rs` |
| `0x10` | `command_suggestions` | `tab_complete` | Bağlı | `CCommandSuggestions` · `net/packet/play.rs` |
| `0x11` | `commands` | `declare_commands` | Kısmi | `CCommands` · `command/client_suggestions.rs` — Bazı argüman türleri için unimplemented! dalı var. |
| `0x12` | `container_close` | `close_window` | Bağlı | `CCloseContainer` · `net/container.rs` |
| `0x13` | `container_set_content` | `window_items` | Bağlı | `CSetContainerContent` · `net/container.rs` |
| `0x14` | `container_set_data` | `craft_progress_bar` | Bağlı | `CSetContainerProperty` · `entity/enchanting.rs` |
| `0x15` | `container_set_slot` | `set_slot` | Bağlı | `CSetContainerSlot` · `entity/use_item.rs` |
| `0x16` | `cookie_request` | · | Kısmi | `CPlayCookieRequest` — Tür tanımlı, bu aşamada gönderim çağrısı bulunamadı. |
| `0x17` | `cooldown` | `set_cooldown` | Eksik | Gönderim bulunamadı |
| `0x18` | `custom_chat_completions` | `chat_suggestions` | Eksik | Gönderim bulunamadı |
| `0x19` | `custom_payload` | · | Eksik | Gönderim bulunamadı |
| `0x1A` | `damage_event` | · | Bağlı | `CDamageEvent` · `entity/living.rs` |
| `0x1B` | `debug_sample` | · | Eksik | Gönderim bulunamadı |
| `0x1C` | `delete_chat` | `hide_message` | Eksik | Gönderim bulunamadı |
| `0x1D` | `disconnect` | `kick_disconnect` | Bağlı | `CPlayDisconnect` · `entity/player.rs` |
| `0x1E` | `disguised_chat` | `profileless_chat` | Bağlı | `CDisguisedChatMessage` · `entity/player.rs` |
| `0x1F` | `entity_event` | `entity_status` | Bağlı | `CEntityStatus` · `world/mod.rs` |
| `0x20` | `entity_position_sync` | `sync_entity_position` | Eksik | Gönderim bulunamadı |
| `0x21` | `explode` | `explosion` | Bağlı | `CExplosion` · `world/mod.rs` |
| `0x22` | `forget_level_chunk` | `unload_chunk` | Bağlı | `CUnloadChunk` · `entity/player.rs` |
| `0x23` | `game_event` | `game_state_change` | Bağlı | `CGameEvent` · `entity/player.rs` |
| `0x24` | `horse_screen_open` | `open_horse_window` | Bağlı | `CHorseScreen` · `entity/riding.rs` |
| `0x25` | `hurt_animation` | · | Bağlı | `CHurtAnimation` · `entity/living.rs` |
| `0x26` | `initialize_border` | `initialize_world_border` | Bağlı | `CInitializeWorldBorder` · `world/border.rs` |
| `0x27` | `keep_alive` | · | Bağlı | `CKeepAlive` · `entity/player.rs` |
| `0x28` | `level_chunk_with_light` | `map_chunk` | Kısmi | `CChunkData` · `entity/player.rs` — Biyom ve blok varlığı yazımı eksik. |
| `0x29` | `level_event` | `world_event` | Bağlı | `CWorldEvent` · `block/fixtures.rs` |
| `0x2A` | `level_particles` | `world_particles` | Bağlı | `CParticle` · `entity/player.rs` |
| `0x2B` | `light_update` | `update_light` | Eksik | Gönderim bulunamadı |
| `0x2C` | `login` | · | Bağlı | `CLogin` · `world/mod.rs` |
| `0x2D` | `map_item_data` | `map` | Kısmi | `CMapPixels` · `entity/maps.rs` — 128 × 128 piksel ve tek isteğe bağlı işaretçi. |
| `0x2E` | `merchant_offers` | `trade_list` | Eksik | Gönderim bulunamadı |
| `0x2F` | `move_entity_pos` | `rel_entity_move` | Bağlı | `CUpdateEntityPos` · `net/packet/play.rs` |
| `0x30` | `move_entity_pos_rot` | `entity_move_look` | Bağlı | `CUpdateEntityPosRot` · `net/packet/play.rs` |
| `0x31` | `move_minecart_along_track` | `move_minecart` | Eksik | Gönderim bulunamadı |
| `0x32` | `move_entity_rot` | `entity_look` | Bağlı | `CUpdateEntityRot` · `entity/mod.rs` |
| `0x33` | `move_vehicle` | `vehicle_move` | Eksik | Gönderim bulunamadı |
| `0x34` | `open_book` | · | Eksik | Gönderim bulunamadı |
| `0x35` | `open_screen` | `open_window` | Bağlı | `COpenScreen` · `net/container.rs` |
| `0x36` | `open_sign_editor` | `open_sign_entity` | Bağlı | `COpenSignEditor` · `net/packet/play.rs` |
| `0x37` | `ping` | · | Eksik | Gönderim bulunamadı |
| `0x38` | `pong_response` | `ping_response` | Bağlı | `CPingResponse` · `net/packet/play.rs` |
| `0x39` | `place_ghost_recipe` | `craft_recipe_response` | Eksik | Gönderim bulunamadı |
| `0x3A` | `player_abilities` | `abilities` | Bağlı | `CPlayerAbilities` · `entity/player.rs` |
| `0x3B` | `player_chat` | · | Kısmi | `CPlayerChatMessage` · `net/packet/play.rs` — Önceki mesajların zinciri tamamlanmıyor. |
| `0x3C` | `player_combat_end` | `end_combat_event` | Eksik | Gönderim bulunamadı |
| `0x3D` | `player_combat_enter` | `enter_combat_event` | Eksik | Gönderim bulunamadı |
| `0x3E` | `player_combat_kill` | `death_combat_event` | Bağlı | `CCombatDeath` · `entity/player.rs` |
| `0x3F` | `player_info_remove` | `player_remove` | Bağlı | `CRemovePlayerInfo` · `world/mod.rs` |
| `0x40` | `player_info_update` | `player_info` | Kısmi | `CPlayerInfoUpdate` · `entity/player.rs` — Gecikme, görünen isim, sıra ve sohbet başlatma dalları todo! içeriyor. |
| `0x41` | `player_look_at` | `face_player` | Eksik | Gönderim bulunamadı |
| `0x42` | `player_position` | `position` | Bağlı | `CPlayerPosition` · `entity/player.rs` |
| `0x43` | `player_rotation` | · | Eksik | Gönderim bulunamadı |
| `0x44` | `recipe_book_add` | · | Eksik | Gönderim bulunamadı |
| `0x45` | `recipe_book_remove` | · | Eksik | Gönderim bulunamadı |
| `0x46` | `recipe_book_settings` | · | Eksik | Gönderim bulunamadı |
| `0x47` | `remove_entities` | `entity_destroy` | Bağlı | `CRemoveEntities` · `world/mod.rs` |
| `0x48` | `remove_mob_effect` | `remove_entity_effect` | Bağlı | `CRemoveMobEffect` · `entity/potions.rs` |
| `0x49` | `reset_score` | · | Kısmi | `CResetScore` — Tür tanımlı, bu aşamada gönderim çağrısı bulunamadı. |
| `0x4A` | `resource_pack_pop` | `remove_resource_pack` | Eksik | Gönderim bulunamadı |
| `0x4B` | `resource_pack_push` | `add_resource_pack` | Eksik | Gönderim bulunamadı |
| `0x4C` | `respawn` | · | Bağlı | `CRespawn` · `entity/player.rs` |
| `0x4D` | `rotate_head` | `entity_head_rotation` | Bağlı | `CHeadRot` · `entity/mod.rs` |
| `0x4E` | `section_blocks_update` | `multi_block_change` | Bağlı | `CMultiBlockUpdate` · `world/mod.rs` |
| `0x4F` | `select_advancements_tab` | `select_advancement_tab` | Eksik | Gönderim bulunamadı |
| `0x50` | `server_data` | · | Eksik | Gönderim bulunamadı |
| `0x51` | `set_action_bar_text` | `action_bar` | Bağlı | `CActionBar` · `entity/player.rs` |
| `0x52` | `set_border_center` | `world_border_center` | Bağlı | `CSetBorderCenter` · `world/border.rs` |
| `0x53` | `set_border_lerp_size` | `world_border_lerp_size` | Bağlı | `CSetBorderLerpSize` · `world/border.rs` |
| `0x54` | `set_border_size` | `world_border_size` | Bağlı | `CSetBorderSize` · `world/border.rs` |
| `0x55` | `set_border_warning_delay` | `world_border_warning_delay` | Bağlı | `CSetBorderWarningDelay` · `world/border.rs` |
| `0x56` | `set_border_warning_distance` | `world_border_warning_reach` | Bağlı | `CSetBorderWarningDistance` · `world/border.rs` |
| `0x57` | `set_camera` | `camera` | Eksik | Gönderim bulunamadı |
| `0x58` | `set_chunk_cache_center` | `update_view_position` | Bağlı | `CCenterChunk` · `world/chunker.rs` |
| `0x59` | `set_chunk_cache_radius` | `update_view_distance` | Bağlı | CChunkRadius girişte ve etkin izleme mesafesi değiştiğinde gönderilir. |
| `0x5A` | `set_cursor_item` | · | Eksik | Gönderim bulunamadı |
| `0x5B` | `set_default_spawn_position` | `spawn_position` | Bağlı | CSpawnPosition dünya doğma noktasını ve açısını iletir. |
| `0x5C` | `set_display_objective` | `scoreboard_display_objective` | Bağlı | `CDisplayObjective` · `world/scoreboard.rs` |
| `0x5D` | `set_entity_data` | `entity_metadata` | Bağlı | `CSetEntityMetadata` · `entity/mod.rs` |
| `0x5E` | `set_entity_link` | `attach_entity` | Eksik | Gönderim bulunamadı |
| `0x5F` | `set_entity_motion` | `entity_velocity` | Bağlı | `CEntityVelocity` · `entity/combat.rs` |
| `0x60` | `set_equipment` | `entity_equipment` | Bağlı | `CSetEquipment` · `entity/living.rs` |
| `0x61` | `set_experience` | `experience` | Bağlı | `CSetExperience` · `entity/player.rs` |
| `0x62` | `set_health` | `update_health` | Bağlı | `CSetHealth` · `entity/player.rs` |
| `0x63` | `set_held_slot` | `held_item_slot` | Bağlı | `CSetHeldItem` · `entity/player.rs` |
| `0x64` | `set_objective` | `scoreboard_objective` | Bağlı | `CUpdateObjectives` · `world/scoreboard.rs` |
| `0x65` | `set_passengers` | · | Bağlı | `CPassengers` · `entity/riding.rs` |
| `0x66` | `set_player_inventory` | · | Eksik | Gönderim bulunamadı |
| `0x67` | `set_player_team` | `teams` | Kısmi | Oyuncu çarpışması için takım oluşturma, üye ekleme ve çıkarma |
| `0x68` | `set_score` | `scoreboard_score` | Bağlı | `CUpdateScore` · `world/scoreboard.rs` |
| `0x69` | `set_simulation_distance` | `simulation_distance` | Bağlı | CSimulationDistance sunucu ayarını bildirir. |
| `0x6A` | `set_subtitle_text` | `set_title_subtitle` | Bağlı | `CSubtitle` · `entity/player.rs` |
| `0x6B` | `set_time` | `update_time` | Bağlı | `CUpdateTime` · `entity/player.rs` |
| `0x6C` | `set_title_text` | · | Bağlı | `CTitleText` · `entity/player.rs` |
| `0x6D` | `set_titles_animation` | `set_title_time` | Eksik | Gönderim bulunamadı |
| `0x6E` | `sound_entity` | `entity_sound_effect` | Kısmi | `CEntitySoundEffect` — Tür tanımlı, bu aşamada gönderim çağrısı bulunamadı. |
| `0x6F` | `sound` | `sound_effect` | Bağlı | `CSoundEffect` · `entity/player.rs` |
| `0x70` | `start_configuration` | · | Eksik | Gönderim bulunamadı |
| `0x71` | `stop_sound` | · | Bağlı | `CStopSound` · `entity/player.rs` |
| `0x72` | `store_cookie` | · | Kısmi | `CStoreCookie` — Tür tanımlı, bu aşamada gönderim çağrısı bulunamadı. |
| `0x73` | `system_chat` | · | Bağlı | `CSystemChatMessage` · `entity/player.rs` |
| `0x74` | `tab_list` | `playerlist_header` | Eksik | Gönderim bulunamadı |
| `0x75` | `tag_query` | `nbt_query_response` | Eksik | Gönderim bulunamadı |
| `0x76` | `take_item_entity` | `collect` | Bağlı | `CTakeItemEntity` · `entity/item.rs` |
| `0x77` | `teleport_entity` | `entity_teleport` | Bağlı | `CTeleportEntity` · `entity/mod.rs` |
| `0x78` | `ticking_state` | `set_ticking_state` | Eksik | Gönderim bulunamadı |
| `0x79` | `ticking_step` | `step_tick` | Eksik | Gönderim bulunamadı |
| `0x7A` | `transfer` | · | Bağlı | `CTransfer` · `command/commands/transfer.rs` |
| `0x7B` | `update_advancements` | `advancements` | Eksik | Gönderim bulunamadı |
| `0x7C` | `update_attributes` | `entity_update_attributes` | Eksik | Gönderim bulunamadı |
| `0x7D` | `update_mob_effect` | `entity_effect` | Bağlı | `CUpdateMobEffect` · `entity/player.rs` |
| `0x7E` | `update_recipes` | `declare_recipes` | Eksik | Gönderim bulunamadı |
| `0x7F` | `update_tags` | `tags` | Eksik | Gönderim bulunamadı |
| `0x80` | `projectile_power` | `set_projectile_power` | Eksik | Gönderim bulunamadı |
| `0x81` | `custom_report_details` | · | Eksik | Gönderim bulunamadı |
| `0x82` | `server_links` | · | Kısmi | `CPlayServerLinks` — Tür tanımlı, bu aşamada gönderim çağrısı bulunamadı. |
