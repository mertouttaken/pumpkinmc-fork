CREATE TABLE players (
    uuid UUID PRIMARY KEY NOT NULL,
    username TEXT NOT NULL CHECK (length(username) > 0),
    balance BIGINT NOT NULL DEFAULT 0 CHECK (balance >= 0),
    created_at BIGINT NOT NULL,
    last_seen BIGINT NOT NULL CHECK (last_seen >= created_at)
);

CREATE TABLE islands (
    id UUID PRIMARY KEY NOT NULL,
    owner_uuid UUID NOT NULL REFERENCES players (uuid),
    grid_x INTEGER NOT NULL,
    grid_z INTEGER NOT NULL,
    size_radius INTEGER NOT NULL CHECK (size_radius > 0),
    level BIGINT NOT NULL CHECK (level >= 0),
    gen_tier INTEGER NOT NULL CHECK (gen_tier >= 0),
    spawn_x DOUBLE PRECISION NOT NULL CHECK (spawn_x BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308),
    spawn_y DOUBLE PRECISION NOT NULL CHECK (spawn_y BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308),
    spawn_z DOUBLE PRECISION NOT NULL CHECK (spawn_z BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308),
    locked BOOLEAN NOT NULL,
    UNIQUE (grid_x, grid_z)
);

CREATE INDEX islands_owner_idx ON islands (owner_uuid);

CREATE TABLE island_members (
    island_id UUID NOT NULL REFERENCES islands (id) ON DELETE CASCADE,
    player_uuid UUID NOT NULL REFERENCES players (uuid),
    role TEXT NOT NULL CHECK (role IN ('OWNER', 'CO_OWNER', 'MEMBER', 'COOP')),
    owner_member_uuid UUID GENERATED ALWAYS AS (CASE WHEN role = 'OWNER' THEN player_uuid END) STORED,
    PRIMARY KEY (island_id, player_uuid),
    UNIQUE (island_id, owner_member_uuid)
);

CREATE INDEX island_members_player_idx ON island_members (player_uuid);
CREATE UNIQUE INDEX island_members_owner_idx ON island_members (island_id) WHERE role = 'OWNER';

-- Check the owner and membership together when the creating transaction commits.
ALTER TABLE islands ADD CONSTRAINT islands_owner_membership_fk
    FOREIGN KEY (id, owner_uuid) REFERENCES island_members (island_id, owner_member_uuid)
    DEFERRABLE INITIALLY DEFERRED;

CREATE TABLE auctions (
    id UUID PRIMARY KEY NOT NULL,
    seller_uuid UUID NOT NULL REFERENCES players (uuid),
    item_nbt BYTEA NOT NULL,
    price BIGINT NOT NULL CHECK (price > 0),
    expires_at BIGINT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('ACTIVE', 'SOLD', 'EXPIRED', 'CANCELLED'))
);

CREATE INDEX auctions_seller_idx ON auctions (seller_uuid);
CREATE INDEX auctions_expiration_idx ON auctions (status, expires_at);

CREATE TABLE audit_transactions (
    id UUID PRIMARY KEY NOT NULL,
    from_uuid UUID REFERENCES players (uuid),
    to_uuid UUID REFERENCES players (uuid),
    amount BIGINT NOT NULL CHECK (amount > 0),
    reason TEXT NOT NULL CHECK (length(reason) > 0),
    created_at BIGINT NOT NULL,
    CHECK (from_uuid IS NOT NULL OR to_uuid IS NOT NULL)
);

CREATE INDEX audit_transactions_from_idx ON audit_transactions (from_uuid, created_at);
CREATE INDEX audit_transactions_to_idx ON audit_transactions (to_uuid, created_at);
