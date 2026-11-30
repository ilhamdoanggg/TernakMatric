-- 2026112412_api_gaps_hardening.sql
-- Adds HTTP/sync idempotency columns on outputs, expenses, and sales;
-- inventory adjustment direction; revoked JWT jti tracking; platform super admin support;
-- invited user onboarding tokens; and MILK_OUTPUT_FORECAST formula seed.

-- 1. Idempotency columns on production_outputs, expenses, and sales
ALTER TABLE production_outputs
  ADD COLUMN IF NOT EXISTS idempotency_key uuid;

CREATE UNIQUE INDEX IF NOT EXISTS uq_production_outputs_org_idempotency
  ON production_outputs (organization_id, idempotency_key)
  WHERE idempotency_key IS NOT NULL;

ALTER TABLE expenses
  ADD COLUMN IF NOT EXISTS idempotency_key uuid;

CREATE UNIQUE INDEX IF NOT EXISTS uq_expenses_org_idempotency
  ON expenses (organization_id, idempotency_key)
  WHERE idempotency_key IS NOT NULL;

ALTER TABLE sales
  ADD COLUMN IF NOT EXISTS idempotency_key uuid;

CREATE UNIQUE INDEX IF NOT EXISTS uq_sales_org_idempotency
  ON sales (organization_id, idempotency_key)
  WHERE idempotency_key IS NOT NULL;

-- 2. Explicit adjustment sign support for append-only inventory_transaction_lines (quantity > 0)
ALTER TABLE inventory_transaction_lines
  ADD COLUMN IF NOT EXISTS direction text NOT NULL DEFAULT 'in'
  CHECK (direction IN ('in', 'out'));

-- 3. Platform Super Admin flag on global users + RLS policies for global catalog/plan governance
ALTER TABLE users
  ADD COLUMN IF NOT EXISTS is_platform_admin boolean NOT NULL DEFAULT false;

CREATE POLICY species_platform_admin_write ON species
  FOR ALL
  USING (
    organization_id IS NULL
    AND current_user_id() IS NOT NULL
    AND EXISTS (
      SELECT 1 FROM users u
      WHERE u.id = current_user_id()
        AND u.status = 'active'
        AND u.is_platform_admin = true
    )
  )
  WITH CHECK (
    organization_id IS NULL
    AND is_system = true
    AND current_user_id() IS NOT NULL
    AND EXISTS (
      SELECT 1 FROM users u
      WHERE u.id = current_user_id()
        AND u.status = 'active'
        AND u.is_platform_admin = true
    )
  );

CREATE POLICY subscriptions_platform_admin_select ON subscriptions
  FOR SELECT
  USING (
    current_user_id() IS NOT NULL
    AND EXISTS (
      SELECT 1 FROM users u
      WHERE u.id = current_user_id()
        AND u.status = 'active'
        AND u.is_platform_admin = true
    )
  );

CREATE POLICY subscriptions_platform_admin_write ON subscriptions
  FOR ALL
  USING (
    current_user_id() IS NOT NULL
    AND EXISTS (
      SELECT 1 FROM users u
      WHERE u.id = current_user_id()
        AND u.status = 'active'
        AND u.is_platform_admin = true
    )
  )
  WITH CHECK (
    current_user_id() IS NOT NULL
    AND EXISTS (
      SELECT 1 FROM users u
      WHERE u.id = current_user_id()
        AND u.status = 'active'
        AND u.is_platform_admin = true
    )
  );

-- 4. Revoked JWT token jti registry for logout and token invalidation
CREATE TABLE IF NOT EXISTS revoked_tokens (
  jti uuid PRIMARY KEY,
  user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  token_type text NOT NULL CHECK (token_type IN ('access', 'refresh')),
  expires_at timestamptz NOT NULL,
  revoked_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_revoked_tokens_user_expires
  ON revoked_tokens (user_id, expires_at);

-- 5. Invited user onboarding invitations (tenant-scoped RLS + secure hash lookup)
CREATE TABLE IF NOT EXISTS organization_invitations (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  organization_id uuid NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  member_id uuid NOT NULL,
  user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  role_code varchar(60) NOT NULL,
  token_hash text NOT NULL UNIQUE,
  expires_at timestamptz NOT NULL,
  accepted_at timestamptz,
  created_at timestamptz NOT NULL DEFAULT now(),
  created_by uuid REFERENCES users(id),
  updated_at timestamptz NOT NULL DEFAULT now(),
  updated_by uuid REFERENCES users(id),
  UNIQUE (id, organization_id),
  FOREIGN KEY (member_id, organization_id)
    REFERENCES organization_members(id, organization_id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_org_invitations_org_created
  ON organization_invitations (organization_id, created_at DESC);

CREATE TRIGGER organization_invitations_set_created_by
  BEFORE INSERT ON organization_invitations
  FOR EACH ROW EXECUTE FUNCTION set_created_by_from_context();

CREATE TRIGGER organization_invitations_set_updated_audit
  BEFORE UPDATE ON organization_invitations
  FOR EACH ROW EXECUTE FUNCTION set_updated_audit();

ALTER TABLE organization_invitations ENABLE ROW LEVEL SECURITY;
ALTER TABLE organization_invitations FORCE ROW LEVEL SECURITY;

CREATE POLICY organization_invitations_tenant_isolation ON organization_invitations
  USING (organization_id = current_organization_id())
  WITH CHECK (organization_id = current_organization_id());

-- Narrow lookup helper used only during unauthenticated invite acceptance before setting tenant context.
CREATE OR REPLACE FUNCTION resolve_invitation_by_token_hash(p_token_hash text)
RETURNS TABLE (
  invitation_id uuid,
  organization_id uuid,
  member_id uuid,
  user_id uuid,
  role_code varchar(60),
  expires_at timestamptz,
  accepted_at timestamptz
)
LANGUAGE sql
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
  SELECT oi.id, oi.organization_id, oi.member_id, oi.user_id, oi.role_code, oi.expires_at, oi.accepted_at
  FROM public.organization_invitations oi
  WHERE oi.token_hash = p_token_hash
  LIMIT 1;
$$;

-- 6. Milk output forecast formula registration
INSERT INTO calculation_versions
(code, version, formula_name, formula_definition, effective_from)
VALUES
('MILK_OUTPUT_FORECAST', 1, 'Milk output forecast',
 '{"formula":"lactating_population * expected_milk_yield_liter_per_head_day * days","unit":"liter","warning":"Depends on lactation stage and profile yield"}',
 '2026-01-01T00:00:00Z')
ON CONFLICT (code, version) DO NOTHING;
