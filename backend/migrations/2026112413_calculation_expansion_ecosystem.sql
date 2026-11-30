-- 2026112413_calculation_expansion_ecosystem.sql
-- Calculation formula expansion, escalation/ration/feed-projection/break-even snapshots,
-- extended notifications channels & preferences, hybrid attachments, IoT V2 device auth,
-- operational financial accounts & append-only ledger, and supply/market linkage tables.

-- 1. Expand calculation_runs allowed types and register new calculation_versions
DO $$
DECLARE
  v_con text;
BEGIN
  FOR v_con IN
    SELECT c.conname
    FROM pg_constraint c
    WHERE c.conrelid = 'calculation_runs'::regclass
      AND c.contype = 'c'
      AND pg_get_constraintdef(c.oid) LIKE '%calculation_type%'
  LOOP
    EXECUTE format('ALTER TABLE calculation_runs DROP CONSTRAINT %I', v_con);
  END LOOP;
END $$;

ALTER TABLE calculation_runs
  ADD CONSTRAINT calculation_runs_calculation_type_check CHECK (
    calculation_type IN (
      'capacity','biomass','population','survival_rate','mortality_rate',
      'daily_mortality_rate','mortality_spike','environment_check','escalation_status',
      'fcr','feeding_variance','ration_requirement','feed_stock_projection',
      'weight_gain','abw','sgr','egg_rate','milk_yield',
      'harvest_forecast','hpp','profitability','break_even_price'
    )
  );

INSERT INTO calculation_versions
(code, version, formula_name, formula_definition, effective_from)
VALUES
('DAILY_MORTALITY_RATE', 1, 'Daily acute mortality rate',
 '{"formula":"(daily_mortality / start_of_day_population) * 100","unit":"percent"}',
 '2026-01-01T00:00:00Z'),
('ENVIRONMENT_PROFILE_CHECK', 1, 'Environment threshold evaluation',
 '{"formula":"compare(measured_value, profile_min, profile_max, warning_margin_percent)","unit":"threshold"}',
 '2026-01-01T00:00:00Z'),
('MORTALITY_SPIKE_CHECK', 1, 'Acute mortality spike detector',
 '{"formula":"daily_mr > profile_max OR cumulative_mr > profile_max OR daily_deaths >= trailing_avg * multiplier","unit":"alert"}',
 '2026-01-01T00:00:00Z'),
('ESCALATION_STATUS', 1, 'Four-level cycle risk escalation matrix',
 '{"formula":"classify(daily_mr, cumulative_mr, env_breaches, feeding_variance, growth_slowdown, disease_flag) -> Normal|Waspada|Krisis|GagalSiklus","unit":"escalation_level"}',
 '2026-01-01T00:00:00Z'),
('RATION_REQUIREMENT', 1, 'Recommended daily feed ration',
 '{"formula":"resolve(feeding_rate_basis, feeding_rate_value, active_population, abw_g, meals_per_day)","unit":"kg/day"}',
 '2026-01-01T00:00:00Z'),
('FEED_STOCK_PROJECTION', 1, 'Seven-day feed stock projection and reorder point',
 '{"formula":"max(trailing_7d_avg, guideline_daily) * (lead_time_days + safety_stock_days)","unit":"kg"}',
 '2026-01-01T00:00:00Z'),
('BREAK_EVEN_PRICE', 1, 'Break-even and target margin selling price',
 '{"formula":"(total_cost + projected_additional_cost) / live_or_output_quantity","unit":"currency/unit"}',
 '2026-01-01T00:00:00Z')
ON CONFLICT (code, version) DO NOTHING;

-- 2. Extend notifications channels & add tenant notification preferences
DO $$
DECLARE
  v_con text;
BEGIN
  FOR v_con IN
    SELECT c.conname
    FROM pg_constraint c
    WHERE c.conrelid = 'notifications'::regclass
      AND c.contype = 'c'
      AND pg_get_constraintdef(c.oid) LIKE '%channel%'
  LOOP
    EXECUTE format('ALTER TABLE notifications DROP CONSTRAINT %I', v_con);
  END LOOP;
END $$;

ALTER TABLE notifications
  ADD CONSTRAINT notifications_channel_check CHECK (
    channel IN ('in_app', 'webhook', 'log', 'email', 'push', 'whatsapp')
  );

ALTER TABLE notifications
  ADD COLUMN IF NOT EXISTS target_address text,
  ADD COLUMN IF NOT EXISTS delivered_at timestamptz,
  ADD COLUMN IF NOT EXISTS last_error text;

CREATE TABLE IF NOT EXISTS notification_preferences (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  organization_id uuid NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  user_id uuid REFERENCES users(id) ON DELETE CASCADE,
  channel text NOT NULL CHECK (channel IN ('in_app', 'webhook', 'email', 'push', 'whatsapp')),
  destination text,
  enabled boolean NOT NULL DEFAULT true,
  min_severity text NOT NULL DEFAULT 'info' CHECK (min_severity IN ('info', 'warning', 'critical')),
  created_at timestamptz NOT NULL DEFAULT now(),
  created_by uuid REFERENCES users(id),
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by uuid REFERENCES users(id),
  UNIQUE (id, organization_id),
  UNIQUE NULLS NOT DISTINCT (organization_id, user_id, channel)
);

CREATE INDEX IF NOT EXISTS idx_notification_preferences_org
  ON notification_preferences (organization_id, channel, enabled);

-- 3. Attachments (hybrid local binary storage & external object storage metadata)
CREATE TABLE IF NOT EXISTS attachments (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  organization_id uuid NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  entity_type varchar(80) NOT NULL,
  entity_id uuid NOT NULL,
  file_name text NOT NULL CHECK (file_name <> ''),
  content_type varchar(160) NOT NULL DEFAULT 'application/octet-stream',
  byte_size bigint NOT NULL CHECK (byte_size >= 0),
  storage_driver text NOT NULL CHECK (storage_driver IN ('local', 'external')),
  storage_key text NOT NULL CHECK (storage_key <> ''),
  external_url text,
  checksum_sha256 char(64),
  notes text,
  created_at timestamptz NOT NULL DEFAULT now(),
  created_by uuid REFERENCES users(id),
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by uuid REFERENCES users(id),
  UNIQUE (id, organization_id),
  CHECK (
    (storage_driver = 'local')
    OR (storage_driver = 'external' AND external_url IS NOT NULL AND external_url <> '')
  )
);

CREATE INDEX IF NOT EXISTS idx_attachments_org_entity
  ON attachments (organization_id, entity_type, entity_id, created_at DESC);

-- 4. IoT V2 device credentials & environment sensor binding
DO $$
DECLARE
  v_con text;
BEGIN
  FOR v_con IN
    SELECT c.conname
    FROM pg_constraint c
    WHERE c.conrelid = 'devices'::regclass
      AND c.contype = 'c'
      AND pg_get_constraintdef(c.oid) LIKE '%platform%'
  LOOP
    EXECUTE format('ALTER TABLE devices DROP CONSTRAINT %I', v_con);
  END LOOP;
END $$;

ALTER TABLE devices
  ADD CONSTRAINT devices_platform_check CHECK (platform IN ('web', 'ios', 'android', 'iot'));

ALTER TABLE devices
  ADD COLUMN IF NOT EXISTS unit_id uuid,
  ADD COLUMN IF NOT EXISTS api_key_hash text,
  ADD COLUMN IF NOT EXISTS api_key_prefix varchar(24),
  ADD FOREIGN KEY (unit_id, organization_id) REFERENCES production_units(id, organization_id);

CREATE UNIQUE INDEX IF NOT EXISTS uq_devices_api_key_hash
  ON devices (api_key_hash)
  WHERE api_key_hash IS NOT NULL;

ALTER TABLE environment_readings
  ADD COLUMN IF NOT EXISTS device_id uuid,
  ADD FOREIGN KEY (device_id, organization_id) REFERENCES devices(id, organization_id);

CREATE OR REPLACE FUNCTION resolve_iot_device_by_key_hash(p_key_hash text)
RETURNS TABLE (
  device_id uuid,
  organization_id uuid,
  user_id uuid,
  unit_id uuid,
  revoked_at timestamptz
)
LANGUAGE sql
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
  SELECT d.id, d.organization_id, d.user_id, d.unit_id, d.revoked_at
  FROM public.devices d
  WHERE d.platform = 'iot'
    AND d.api_key_hash = p_key_hash
  LIMIT 1;
$$;

-- 5. Operational financial accounts & append-only account ledger
CREATE TABLE IF NOT EXISTS financial_accounts (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  organization_id uuid NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  code varchar(60) NOT NULL,
  name varchar(160) NOT NULL,
  account_type text NOT NULL CHECK (account_type IN ('cash', 'bank', 'e_wallet', 'other')),
  currency char(3) NOT NULL DEFAULT 'IDR',
  opening_balance numeric(16,2) NOT NULL DEFAULT 0,
  current_balance numeric(16,2) NOT NULL DEFAULT 0,
  is_active boolean NOT NULL DEFAULT true,
  notes text,
  version integer NOT NULL DEFAULT 1 CHECK (version > 0),
  created_at timestamptz NOT NULL DEFAULT now(),
  created_by uuid REFERENCES users(id),
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by uuid REFERENCES users(id),
  UNIQUE (organization_id, code),
  UNIQUE (id, organization_id)
);

CREATE INDEX IF NOT EXISTS idx_financial_accounts_org
  ON financial_accounts (organization_id, is_active, code);

CREATE TABLE IF NOT EXISTS financial_ledger_entries (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  organization_id uuid NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  account_id uuid NOT NULL,
  entry_type text NOT NULL CHECK (
    entry_type IN ('opening', 'expense', 'sale', 'transfer_in', 'transfer_out', 'adjustment', 'reversal')
  ),
  amount numeric(16,2) NOT NULL CHECK (amount <> 0),
  occurred_at timestamptz NOT NULL,
  reference_type varchar(60),
  reference_id uuid,
  notes text,
  idempotency_key uuid NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  created_by uuid REFERENCES users(id),
  UNIQUE (id, organization_id),
  UNIQUE (organization_id, idempotency_key),
  FOREIGN KEY (account_id, organization_id) REFERENCES financial_accounts(id, organization_id)
);

CREATE INDEX IF NOT EXISTS idx_financial_ledger_org_acc_time
  ON financial_ledger_entries (organization_id, account_id, occurred_at DESC);

CREATE TRIGGER trg_financial_ledger_entries_immutable
  BEFORE UPDATE OR DELETE ON financial_ledger_entries
  FOR EACH ROW EXECUTE FUNCTION deny_ledger_mutation();

ALTER TABLE expenses
  ADD COLUMN IF NOT EXISTS financial_account_id uuid,
  ADD FOREIGN KEY (financial_account_id, organization_id)
    REFERENCES financial_accounts(id, organization_id);

ALTER TABLE sales
  ADD COLUMN IF NOT EXISTS financial_account_id uuid,
  ADD FOREIGN KEY (financial_account_id, organization_id)
    REFERENCES financial_accounts(id, organization_id);

-- 6. Supply & Market Linkage (DOC-12: upstream procurement & downstream offtake)
CREATE TABLE IF NOT EXISTS suppliers (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  organization_id uuid NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  code varchar(60) NOT NULL,
  name varchar(180) NOT NULL,
  category text NOT NULL CHECK (
    category IN ('feed', 'forage', 'vitamin_vaccine', 'disinfectant', 'equipment', 'stock', 'other')
  ),
  contact_name varchar(140),
  phone varchar(60),
  email varchar(320),
  service_area text,
  address text,
  is_verified boolean NOT NULL DEFAULT false,
  is_active boolean NOT NULL DEFAULT true,
  notes text,
  version integer NOT NULL DEFAULT 1 CHECK (version > 0),
  created_at timestamptz NOT NULL DEFAULT now(),
  created_by uuid REFERENCES users(id),
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by uuid REFERENCES users(id),
  UNIQUE (organization_id, code),
  UNIQUE (id, organization_id)
);

CREATE TABLE IF NOT EXISTS supplier_catalog_items (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  organization_id uuid NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  supplier_id uuid NOT NULL,
  feed_product_id uuid,
  sku varchar(80) NOT NULL,
  name varchar(180) NOT NULL,
  input_category text NOT NULL CHECK (
    input_category IN ('feed', 'forage', 'vitamin_vaccine', 'disinfectant', 'equipment', 'stock', 'other')
  ),
  unit text NOT NULL DEFAULT 'kg' CHECK (unit IN ('kg', 'g', 'bag', 'unit', 'liter', 'other')),
  moq numeric(14,3) NOT NULL DEFAULT 1 CHECK (moq > 0),
  indicative_price numeric(16,2) NOT NULL CHECK (indicative_price >= 0),
  currency char(3) NOT NULL DEFAULT 'IDR',
  nutrition_specs jsonb NOT NULL DEFAULT '{}'::jsonb,
  is_active boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT now(),
  created_by uuid REFERENCES users(id),
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by uuid REFERENCES users(id),
  UNIQUE (id, organization_id),
  UNIQUE (supplier_id, sku),
  FOREIGN KEY (supplier_id, organization_id) REFERENCES suppliers(id, organization_id),
  FOREIGN KEY (feed_product_id, organization_id) REFERENCES feed_products(id, organization_id)
);

CREATE TABLE IF NOT EXISTS group_buying_pools (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  organization_id uuid NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  code varchar(60) NOT NULL,
  title varchar(180) NOT NULL,
  supplier_id uuid,
  region text,
  target_delivery_date date,
  status text NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'locked', 'ordered', 'delivered', 'cancelled')),
  notes text,
  version integer NOT NULL DEFAULT 1 CHECK (version > 0),
  created_at timestamptz NOT NULL DEFAULT now(),
  created_by uuid REFERENCES users(id),
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by uuid REFERENCES users(id),
  UNIQUE (organization_id, code),
  UNIQUE (id, organization_id),
  FOREIGN KEY (supplier_id, organization_id) REFERENCES suppliers(id, organization_id)
);

CREATE TABLE IF NOT EXISTS purchase_orders (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  organization_id uuid NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  po_number varchar(80) NOT NULL,
  supplier_id uuid NOT NULL,
  warehouse_id uuid NOT NULL,
  group_buying_pool_id uuid,
  order_date date NOT NULL,
  expected_delivery_date date,
  status text NOT NULL DEFAULT 'draft' CHECK (
    status IN ('draft', 'submitted', 'confirmed', 'received', 'cancelled')
  ),
  total_amount numeric(16,2) NOT NULL DEFAULT 0 CHECK (total_amount >= 0),
  currency char(3) NOT NULL DEFAULT 'IDR',
  inventory_transaction_id uuid,
  financial_account_id uuid,
  notes text,
  version integer NOT NULL DEFAULT 1 CHECK (version > 0),
  idempotency_key uuid NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  created_by uuid REFERENCES users(id),
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by uuid REFERENCES users(id),
  UNIQUE (organization_id, po_number),
  UNIQUE (organization_id, idempotency_key),
  UNIQUE (id, organization_id),
  FOREIGN KEY (supplier_id, organization_id) REFERENCES suppliers(id, organization_id),
  FOREIGN KEY (warehouse_id, organization_id) REFERENCES warehouses(id, organization_id),
  FOREIGN KEY (group_buying_pool_id, organization_id)
    REFERENCES group_buying_pools(id, organization_id),
  FOREIGN KEY (inventory_transaction_id, organization_id)
    REFERENCES inventory_transactions(id, organization_id),
  FOREIGN KEY (financial_account_id, organization_id)
    REFERENCES financial_accounts(id, organization_id)
);

CREATE TABLE IF NOT EXISTS purchase_order_items (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  organization_id uuid NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  purchase_order_id uuid NOT NULL,
  catalog_item_id uuid,
  feed_product_id uuid,
  description text NOT NULL,
  quantity numeric(14,3) NOT NULL CHECK (quantity > 0),
  unit text NOT NULL DEFAULT 'kg' CHECK (unit IN ('kg', 'g', 'bag', 'unit', 'liter', 'other')),
  unit_price numeric(16,2) NOT NULL CHECK (unit_price >= 0),
  line_total numeric(16,2) NOT NULL CHECK (line_total >= 0),
  lot_code varchar(100),
  expiry_date date,
  created_at timestamptz NOT NULL DEFAULT now(),
  created_by uuid REFERENCES users(id),
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by uuid REFERENCES users(id),
  UNIQUE (id, organization_id),
  FOREIGN KEY (purchase_order_id, organization_id)
    REFERENCES purchase_orders(id, organization_id),
  FOREIGN KEY (catalog_item_id, organization_id)
    REFERENCES supplier_catalog_items(id, organization_id),
  FOREIGN KEY (feed_product_id, organization_id)
    REFERENCES feed_products(id, organization_id)
);

CREATE TABLE IF NOT EXISTS buyers (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  organization_id uuid NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  code varchar(60) NOT NULL,
  name varchar(180) NOT NULL,
  buyer_type text NOT NULL CHECK (
    buyer_type IN ('collector', 'market', 'cooperative', 'slaughterhouse', 'processor', 'horeca', 'other')
  ),
  preferred_species jsonb NOT NULL DEFAULT '[]'::jsonb,
  preferred_grades text,
  payment_terms text,
  contact_name varchar(140),
  phone varchar(60),
  email varchar(320),
  region text,
  is_active boolean NOT NULL DEFAULT true,
  notes text,
  version integer NOT NULL DEFAULT 1 CHECK (version > 0),
  created_at timestamptz NOT NULL DEFAULT now(),
  created_by uuid REFERENCES users(id),
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by uuid REFERENCES users(id),
  UNIQUE (organization_id, code),
  UNIQUE (id, organization_id)
);

CREATE TABLE IF NOT EXISTS harvest_listings (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  organization_id uuid NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  batch_id uuid NOT NULL,
  species_id uuid NOT NULL REFERENCES species(id),
  status text NOT NULL DEFAULT 'published' CHECK (
    status IN ('draft', 'published', 'partially_booked', 'fulfilled', 'closed')
  ),
  estimated_quantity_kg numeric(14,3) NOT NULL CHECK (estimated_quantity_kg > 0),
  booked_quantity_kg numeric(14,3) NOT NULL DEFAULT 0 CHECK (booked_quantity_kg >= 0),
  estimated_abw_g numeric(12,3) CHECK (estimated_abw_g IS NULL OR estimated_abw_g > 0),
  size_grade text,
  min_offer_price_per_kg numeric(16,2) NOT NULL CHECK (min_offer_price_per_kg >= 0),
  hpp_reference_per_kg numeric(16,2) CHECK (hpp_reference_per_kg IS NULL OR hpp_reference_per_kg >= 0),
  currency char(3) NOT NULL DEFAULT 'IDR',
  harvest_window_start date NOT NULL,
  harvest_window_end date NOT NULL,
  location_label text,
  notes text,
  version integer NOT NULL DEFAULT 1 CHECK (version > 0),
  created_at timestamptz NOT NULL DEFAULT now(),
  created_by uuid REFERENCES users(id),
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by uuid REFERENCES users(id),
  UNIQUE (id, organization_id),
  FOREIGN KEY (batch_id, organization_id) REFERENCES production_batches(id, organization_id),
  CHECK (harvest_window_end >= harvest_window_start)
);

CREATE TRIGGER trg_harvest_listings_species_tenant
  BEFORE INSERT OR UPDATE OF species_id, organization_id ON harvest_listings
  FOR EACH ROW EXECUTE FUNCTION assert_global_or_tenant_ref('species_id', 'species');

CREATE TABLE IF NOT EXISTS offtake_offers (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  organization_id uuid NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  harvest_listing_id uuid NOT NULL,
  buyer_id uuid NOT NULL,
  requested_quantity_kg numeric(14,3) NOT NULL CHECK (requested_quantity_kg > 0),
  offered_price_per_kg numeric(16,2) NOT NULL CHECK (offered_price_per_kg >= 0),
  currency char(3) NOT NULL DEFAULT 'IDR',
  pickup_date date,
  status text NOT NULL DEFAULT 'pending' CHECK (
    status IN ('pending', 'accepted', 'rejected', 'fulfilled', 'cancelled')
  ),
  sale_id uuid,
  notes text,
  version integer NOT NULL DEFAULT 1 CHECK (version > 0),
  idempotency_key uuid NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  created_by uuid REFERENCES users(id),
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by uuid REFERENCES users(id),
  UNIQUE (id, organization_id),
  UNIQUE (organization_id, idempotency_key),
  FOREIGN KEY (harvest_listing_id, organization_id)
    REFERENCES harvest_listings(id, organization_id),
  FOREIGN KEY (buyer_id, organization_id) REFERENCES buyers(id, organization_id),
  FOREIGN KEY (sale_id, organization_id) REFERENCES sales(id, organization_id)
);

-- Indexes with leading organization_id across new linkage & purchase tables
CREATE INDEX IF NOT EXISTS idx_suppliers_org ON suppliers (organization_id, category, is_active);
CREATE INDEX IF NOT EXISTS idx_supplier_catalog_org ON supplier_catalog_items (organization_id, supplier_id);
CREATE INDEX IF NOT EXISTS idx_purchase_orders_org_status ON purchase_orders (organization_id, status, order_date DESC);
CREATE INDEX IF NOT EXISTS idx_po_items_org_po ON purchase_order_items (organization_id, purchase_order_id);
CREATE INDEX IF NOT EXISTS idx_buyers_org ON buyers (organization_id, buyer_type, is_active);
CREATE INDEX IF NOT EXISTS idx_harvest_listings_org ON harvest_listings (organization_id, status, harvest_window_start);
CREATE INDEX IF NOT EXISTS idx_offtake_offers_org ON offtake_offers (organization_id, harvest_listing_id, status);

-- Audit triggers & strict RLS across all new tenant tables
DO $$
DECLARE t text;
BEGIN
  FOREACH t IN ARRAY ARRAY[
    'notification_preferences',
    'attachments',
    'financial_accounts',
    'financial_ledger_entries',
    'suppliers',
    'supplier_catalog_items',
    'group_buying_pools',
    'purchase_orders',
    'purchase_order_items',
    'buyers',
    'harvest_listings',
    'offtake_offers'
  ]
  LOOP
    EXECUTE format(
      'CREATE TRIGGER %I_set_created_by BEFORE INSERT ON %I FOR EACH ROW EXECUTE FUNCTION set_created_by_from_context()',
      t, t
    );
    IF t <> 'financial_ledger_entries' THEN
      EXECUTE format(
        'CREATE TRIGGER %I_set_updated_audit BEFORE UPDATE ON %I FOR EACH ROW EXECUTE FUNCTION set_updated_audit()',
        t, t
      );
    END IF;
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', t);
    EXECUTE format(
      'CREATE POLICY tenant_isolation ON %I USING (organization_id = current_organization_id()) WITH CHECK (organization_id = current_organization_id())',
      t
    );
  END LOOP;
END $$;
