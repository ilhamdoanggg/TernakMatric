-- 2026112411_worker_snapshots_outbox.sql
-- Adds daily snapshot deduplication constraints, optional low-stock thresholds,
-- outbox deduplication & publish tracking, and tenant-isolated notifications table.

ALTER TABLE calculation_runs
  ADD COLUMN IF NOT EXISTS snapshot_date date;

CREATE UNIQUE INDEX IF NOT EXISTS uq_calculation_runs_daily_batch
  ON calculation_runs (organization_id, batch_id, calculation_version_id, calculation_type, snapshot_date)
  WHERE batch_id IS NOT NULL AND snapshot_date IS NOT NULL;

CREATE UNIQUE INDEX IF NOT EXISTS uq_calculation_runs_daily_unit
  ON calculation_runs (organization_id, unit_id, calculation_version_id, calculation_type, snapshot_date)
  WHERE unit_id IS NOT NULL AND snapshot_date IS NOT NULL;

ALTER TABLE feed_products
  ADD COLUMN IF NOT EXISTS min_stock_kg numeric(14,3)
  CHECK (min_stock_kg IS NULL OR min_stock_kg >= 0);

ALTER TABLE outbox_events
  ADD COLUMN IF NOT EXISTS dedup_key text,
  ADD COLUMN IF NOT EXISTS publish_attempts integer NOT NULL DEFAULT 0 CHECK (publish_attempts >= 0),
  ADD COLUMN IF NOT EXISTS last_error text;

ALTER TABLE outbox_events
  ADD CONSTRAINT uq_outbox_events_id_org UNIQUE (id, organization_id);

CREATE UNIQUE INDEX IF NOT EXISTS uq_outbox_events_org_dedup
  ON outbox_events (organization_id, dedup_key)
  WHERE dedup_key IS NOT NULL;

CREATE TABLE IF NOT EXISTS notifications (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  organization_id uuid NOT NULL REFERENCES organizations(id),
  outbox_event_id bigint NOT NULL,
  channel text NOT NULL CHECK (channel IN ('in_app', 'webhook', 'log')),
  severity text NOT NULL DEFAULT 'info' CHECK (severity IN ('info', 'warning', 'critical')),
  event_type varchar(100) NOT NULL,
  title text NOT NULL,
  message text NOT NULL,
  payload jsonb NOT NULL DEFAULT '{}'::jsonb,
  status text NOT NULL DEFAULT 'sent' CHECK (status IN ('pending', 'sent', 'failed')),
  read_at timestamptz,
  created_at timestamptz NOT NULL DEFAULT now(),
  created_by uuid REFERENCES users(id),
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by uuid REFERENCES users(id),
  UNIQUE (id, organization_id),
  UNIQUE (organization_id, outbox_event_id, channel),
  FOREIGN KEY (outbox_event_id, organization_id)
    REFERENCES outbox_events(id, organization_id)
);

CREATE INDEX IF NOT EXISTS idx_notifications_org_created
  ON notifications (organization_id, created_at DESC);

CREATE TRIGGER notifications_set_created_by
  BEFORE INSERT ON notifications
  FOR EACH ROW EXECUTE FUNCTION set_created_by_from_context();

CREATE TRIGGER notifications_set_updated_audit
  BEFORE UPDATE ON notifications
  FOR EACH ROW EXECUTE FUNCTION set_updated_audit();

ALTER TABLE notifications ENABLE ROW LEVEL SECURITY;
ALTER TABLE notifications FORCE ROW LEVEL SECURITY;

CREATE POLICY tenant_isolation ON notifications
  USING (organization_id = current_organization_id())
  WITH CHECK (organization_id = current_organization_id());
