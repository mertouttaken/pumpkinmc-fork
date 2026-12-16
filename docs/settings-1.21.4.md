# Pumpkin 1.21.4 sunucu ayarları

[Örnek TOML](features-example.toml) içindeki bölümleri sunucunun `config/features.toml` dosyasında düzenle. Aynı başlığı iki kez ekleme. Ayarlar başlangıçta okunur. 20 TPS hızında 20 tick bir saniye sürer.

## Spawner ve mob sınırları

`/spawner give Alex zombie 2` çevrimiçi Alex'e iki zombi spawner'ı verir. Yetki seviyesi 2 gerekir. Tek oyuncu, 1–2304 adet ve yaşayan mob kimliği kabul edilir. Tür adı büyük veya küçük harfle ve `minecraft:` ön ekiyle yazılabilir. Envanterde yer yoksa işlem iptal edilir. Eşya türü 1.21.4 item_name bileşeninde taşınır. Yerleştirilen bloklar dünya klasöründeki `pumpkin-spawners-v1.json` dosyasında saklanır. Yedek alırken bu dosyayı da kopyala.

Java 1.21.4 JAR içindeki BaseSpawner kurucusundan ve Mojang eşlemelerinden doğrulanan ayarlar aşağıdadır.

| [spawner] anahtarı | Varsayılan | Uygulama |
|---|---:|---|
| MinSpawnDelay | 200 | En düşük bekleme |
| MaxSpawnDelay | 800 | Üst sınır hariç, eşitse sabit bekleme |
| SpawnCount | 4 | Tur başına deneme sayısı |
| MaxNearbyEntities | 6 | Aynı türün yakındaki sayısı |
| RequiredPlayerRange | 16 | Seyirci olmayan canlı oyuncuya uzaklık, blok |
| SpawnRange | 4 | Yatay dağılım, blok |

Yeni spawner 20 tick bekler. Başarı veya yakın çevre sınırında yeni süre seçilir. Başarısız konumlarda sayaç sıfırda kalır. `performance.mob_spawner_tick_rate` varsayılan olarak 1, 0 ile kapalıdır. Işık ve çarpışma kontrolleri yaklaşık çalışır. Trial spawner ve dışarıdan gelen chunk NBT verileri desteklenmez.

`[chunk_mob_limits]` içinde `ZOMBIE = 100` her 16×16 chunk için ayrı hesaplanır. Türü kaldırmak sınırı kaldırır, 0 yeni doğumları engeller. Doğal doğma, spawner, yumurta, çiftleşme ve summon aynı kontrolü kullanır. Başka chunk'tan yürüyen veya kayıttan yüklenen moblar silinmez. Mevcut sayı sınırı geçerse sayı düşünceye kadar yenisi doğmaz.

## Dosya incelemesinden uygulanan ayarlar

| Kaynak | Pumpkin karşılığı ve kapsamı |
|---|---|
| bukkit.yml | `spawn_limits` dünya başına doğal doğum üst sınırı, `ticks_per` denemeler arası tick, `chunk_gc.period_in_ticks` izlenmeyen chunk'ların kayıt ve temizlik taraması. 0 taramayı durdurur. |
| spigot.yml | `performance.mob_spawn_range` chunk cinsinden, simülasyon mesafesi ve 8 ile sınırlı. `item_despawn_rate` düşmüş eşya ömrü, `arrow_despawn_rate` ve `trident_despawn_rate` uçuş zaman aşımı. Çarpma sonrası yerdeki ok simülasyonu ayrı bir eksiktir. `merge_radius` yeni düşen eşya ve XP için blok cinsinden. Aynı eşya ve bileşenler yığın sınırına kadar birleşir. |
| paper.yml | `performance.chunk_tasks_per_tick` oyuncu başına chunk gönderimi ve temizlik turu başına üst sınır. Dünya üretim iş parçacıklarını sınırlamaz. `entity_tracking_range.player_collisions = false` aynı takımdaki oyuncuların temasla itmesini kapatır. Takım kullanan eklentilerle çakışabilir. |
| tuinity.yml | `max_unacked_chunk_batches` istemci yanıtı gelmeden gönderilebilecek grup sayısı. İstemcinin hız bildirimi ayrıca 1–64 aralığında sınırlanır. |
| purpur.yml | `piston_push_limit` blok sayısı, `breeding_delay_ticks` çiftleşme sonrası bekleme. |
| server.properties | `spawn_animals` ve `spawn_monsters` doğal üretimi ayrı açar. Bağlantı, dünya ve kimlik doğrulama değerleri içe aktarılmaz. |

Doğal doğum bu sürümde yüklü yüzeylerde inek, koyun, domuz, tavuk, zombi, iskelet ve creeper ile sınırlı. Tam biyom dağılımı, blok ışığı ve mağara denemeleri yok. `allow_end` boyut listesini denetler. Çatal yalnızca Overworld dünyasını oluşturur.

`entity_tracking_range` oyuncu dışındaki varlıkların izlenmesini yatay blok uzaklığı ve izlenen chunk'larla sınırlar. `hysteresis` sınırda tekrarlı kaybolmayı azaltan ek çıkış mesafesidir. `update_interval_ticks` izleyici yenileme aralığıdır. `entity_activation_range` yerdeki hayvan ve hedef kovalayan mobların aktif mesafesidir. 0 sürekli aktiftir. `wake_up_inactive` içindeki every ve for değerleri uzak mobların kaç tick arayla kaç tick çalışacağını belirler.

`hopper.items_per_second = 2.5` 20 TPS'de 8 tick başına bir eşya hedefler. Giriş ve çıkış ayrı hesaplanır. `pickup_interval_ticks` yerdeki eşyaları tarama sıklığıdır. `disable_move_event` aktarım olayını kapatır.

`[auto_piston]` bölümü redstone gerektirmeden pistonun baktığı blokta büyüyen ekinleri otomatik hasat eder. Vanilla uyumu için `enabled = false` ile başlar. `delay_ticks` (varsayılan 10) hasat gecikmesini, `include_sticky_piston` yapışkan piston desteğini, `disabled_worlds` devre dışı bırakılan dünyaları ve `crops` hasat edilecek blok adlarını (`sugar_cane`, `bamboo`, `cactus`, `melon`, `pumpkin`, `kelp`, `kelp_plant`) belirler.

`[mob_ai]` bölümü gelişmiş mob yapay zekasını ince ayarlar: 3B A* yol bulma (`astar_enabled`, `astar_max_expansions`, `astar_repath_interval_ticks`), uçan/suda yaşayan 3B hareket (`flying_and_aquatic_ai`), özgün düşman mekanikleri (`skeleton_strafing`, `spider_climbing_and_leap`, `enderman_teleport`, `blaze_volley_count`, `boss_and_ghast_griefing`), boss yapay zekası (`boss_ai_enabled`, `warden_sonic_boom`) ve köylü meslek/seviyeli ticaret/raid sistemi (`villager_professions_and_leveling`, `villager_trade_limit`, `raids_enabled`, `raid_waves`).

`[redstone]` bölümü Comparator, Dispenser, Dropper, Crafter tetikleme gecikmeleri (`dispenser_trigger_delay_ticks`), dağıtıcı TNT/sıvı izinleri (`dispenser_tnt_and_fluids`) ve Slime/Honey piston mekaniklerini (`slime_honey_pistons`) kontrol eder.

`[world_physics]` bölümü düşen bloklar (`falling_blocks_enabled`, `anvil_fall_damage`), sıvı fiziği (`fluid_flow_enabled`, `infinite_water_sources`, `lava_water_reactions`), ateş yayılımı (`fire_spread_enabled`) ve sürekli Beacon alan etkisini (`beacon_aoe_enabled`, `beacon_pulse_interval_ticks`) yönetir.

`[survival]` bölümü su altı boğulma (`drowning_enabled`), ateş/lav/kamp ateşi/magma (`fire_and_lava_hazards`), toz kar donması (`powder_snow_freezing`), kaktüs/tatlı orman meyvesi (`cactus_and_berry_damage`), blok içi boğulma (`suffocation_damage`), void hasarı (`void_damage_enabled`), kalkan bloklama (`shield_blocking_enabled`), Ölümsüzlük Totemi (`totem_of_undying_enabled`) ve vanilla zırh/toughness formülünü (`vanilla_armor_formula`) ayrı ayrı açıp kapatır.

`messages` komut, whitelist, ban, IP ban, sürüm, kapasite, kapanma ve yeniden başlatma metinlerini içerir. `{command}`, `{version}` ve `{reason}` alanları otomatik doldurulur. Whitelist başlangıçta kapalıdır. `/restart` seviye 4 gerektirir ve aynı programı yeniden başlatır. `save_on_restart` toplu oyuncu kaydını yönetir. Dünya kapanış kaydı her zaman çalışır.

## Protokol ve eklenti kapsamı

[Spigot API GitHub arşivi](https://github.com/SpigotMC/Spigot-API) ve [1.21.4 kaynak paketi](https://hub.spigotmc.org/nexus/content/repositories/snapshots/org/spigotmc/spigot-api/1.21.4-R0.1-SNAPSHOT/) ile [Purpur 1.21.4 kaynak ağacı](https://github.com/PurpurMC/Purpur/tree/51aafbc731b33dfebc4b6180970570cfbbd14d3c) incelendi. Spigot 1.21.4-R0.1-20250325.160956-56 içinde üst sınıflar dahil 281 Event.java son ekli dosya, Purpur tarafında 19 doğrudan olay sınıfı görüldü.

[Oyun olayları](../pumpkin/src/plugin/api/events/gameplay.rs) etkileşim, envanter, hareket, komut, kanal, araç, TNT ve spawner yollarına bağlanır. [Paket olayları](../pumpkin/src/plugin/api/events/network.rs) Play aşamasında gelen ve giden paketleri Rust eklentilerine açar. Java eklentileri doğrudan çalışmaz. İmzalı komutların kriptografik doğrulaması eksik olduğundan gerçek imza taşıyan komutlar kabul edilmez. [234 satırlık paket denetimi](protocol-1.21.4.md) kapsamı ayrı ayrı gösterir.

Mob davranışlarında takip, yakın saldırı, menzilli saldırı, kaçma, yem takibi ve yerel engel aşma geliştirildi. Tam yol arama, özel boss davranışları ve türlere özgü tüm hedef kuralları henüz yok.

## Kapsam Dışı (Bilinçli Olarak Eklenmeyecekler)

- **Advancement (İlerleme) sistemi** bu çatalın kapsamı dışındadır ve eklenmeyecektir.
- **`/execute`, `/fill`, `/clone`, `/data`, `/locate`** komutları bu çatalda bilinçli olarak yer almayacaktır.
