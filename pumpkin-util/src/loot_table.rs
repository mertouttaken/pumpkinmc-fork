#[derive(Clone, Debug)]
pub struct LootTable {
    pub functions: &'static [LootFunction],
    pub r#type: LootTableType,
    pub random_sequence: Option<&'static str>,
    pub pools: Option<&'static [LootPool]>,
}

#[derive(Clone, Debug)]
pub struct LootPool {
    pub functions: &'static [LootFunction],
    pub conditions: &'static [LootCondition],
    pub entries: &'static [LootPoolEntry],
    pub rolls: f32,
    pub bonus_rolls: f32,
}

#[derive(Clone, Debug)]
pub struct ItemEntry {
    pub functions: &'static [LootFunction],
    pub name: &'static str,
}

#[derive(Clone, Debug)]
pub struct AlternativeEntry {
    pub children: &'static [LootPoolEntry],
}

#[derive(Clone, Debug)]
pub enum LootPoolEntryTypes {
    Empty,
    Item(ItemEntry),
    LootTable,
    Dynamic(&'static str),
    Tag,
    Alternatives(AlternativeEntry),
    Sequence,
    Group,
}

#[derive(Clone, Debug)]
pub struct LootFunction {
    pub conditions: &'static [LootCondition],
    pub action: LootAction,
}

#[derive(Clone, Debug)]
pub enum LootAction {
    Add(i8),
    SetRange(u8, u8),
    SetBinomial(u8, f32),
    Limit(u8, u8),
    OreBonus,
    UniformBonus(u8),
    BinomialBonus(u8, f32),
    ExplosionDecay,
    CopyState(&'static [&'static str]),
    CopyComponents(&'static [&'static str]),
}

#[derive(Clone, Debug)]
pub enum LootCondition {
    Inverted(&'static LootCondition),
    AnyOf(&'static [LootCondition]),
    AllOf(&'static [LootCondition]),
    RandomChance(f32),
    RandomChanceWithEnchantedBonus,
    EntityProperties,
    KilledByPlayer,
    EntityScores,
    BlockStateProperty {
        properties: &'static [(&'static str, &'static str)],
    },
    Tool(&'static str),
    SilkTouch,
    TableBonus(&'static [f32]),
    SurvivesExplosion,
    DamageSourceProperties,
    LocationCheck,
    WeatherCheck,
    Reference,
    TimeCheck,
    ValueCheck,
    EnchantmentActiveCheck,
}

#[derive(Clone, Debug)]
pub struct LootPoolEntry {
    pub content: LootPoolEntryTypes,
    pub conditions: Option<&'static [LootCondition]>,
}

#[derive(Clone, Debug)]
pub enum LootTableType {
    /// Nothing will be dropped
    Empty,
    /// A block will be dropped
    Block,
    /// An item will be dropped
    Chest,
}
