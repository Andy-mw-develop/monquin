-- Esquema inicial de MONQUIN.
-- El dinero se guarda SIEMPRE en céntimos (BIGINT) para evitar errores de redondeo.

CREATE EXTENSION IF NOT EXISTS pg_trgm;

-- Productos ---------------------------------------------------------------
CREATE TABLE productos (
    id              BIGSERIAL   PRIMARY KEY,
    codigo          TEXT        NOT NULL,            -- SKU o código de barras
    nombre          TEXT        NOT NULL,
    precio_centimos BIGINT      NOT NULL CHECK (precio_centimos >= 0),
    stock           INTEGER     NOT NULL DEFAULT 0 CHECK (stock >= 0),
    activo          BOOLEAN     NOT NULL DEFAULT TRUE,
    creado_en       TIMESTAMPTZ NOT NULL DEFAULT now(),
    actualizado_en  TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- El código solo debe ser único entre productos activos.
CREATE UNIQUE INDEX productos_codigo_activo ON productos (codigo) WHERE activo;
-- Búsqueda rápida por fragmentos de texto (ILIKE '%...%').
CREATE INDEX productos_nombre_trgm ON productos USING gin (nombre gin_trgm_ops);
CREATE INDEX productos_codigo_trgm ON productos USING gin (codigo gin_trgm_ops);

-- Tickets de venta ---------------------------------------------------------
CREATE TABLE tickets (
    id             BIGSERIAL   PRIMARY KEY,           -- también es el número de ticket
    fecha          TIMESTAMPTZ NOT NULL DEFAULT now(),
    total_centimos BIGINT      NOT NULL DEFAULT 0,
    anulado        BOOLEAN     NOT NULL DEFAULT FALSE,
    anulado_en     TIMESTAMPTZ,
    origen         TEXT        NOT NULL DEFAULT 'pc'  -- 'pc' | 'movil'
);
CREATE INDEX tickets_fecha ON tickets (fecha DESC);

-- Las líneas guardan una copia de nombre y precio: si el producto cambia
-- después, el ticket histórico no se altera.
CREATE TABLE ticket_lineas (
    id                   BIGSERIAL PRIMARY KEY,
    ticket_id            BIGINT    NOT NULL REFERENCES tickets(id),
    producto_id          BIGINT    REFERENCES productos(id),
    codigo               TEXT      NOT NULL,
    nombre               TEXT      NOT NULL,
    cantidad             INTEGER   NOT NULL CHECK (cantidad > 0),
    precio_unit_centimos BIGINT    NOT NULL,
    subtotal_centimos    BIGINT    NOT NULL
);
CREATE INDEX ticket_lineas_ticket ON ticket_lineas (ticket_id);

-- Historial de movimientos de stock (kardex) -------------------------------
CREATE TABLE movimientos_stock (
    id          BIGSERIAL   PRIMARY KEY,
    producto_id BIGINT      NOT NULL REFERENCES productos(id),
    cantidad    INTEGER     NOT NULL,                -- positivo entra, negativo sale
    motivo      TEXT        NOT NULL CHECK (motivo IN ('alta', 'entrada', 'ajuste', 'venta', 'anulacion')),
    ticket_id   BIGINT      REFERENCES tickets(id),
    fecha       TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX movimientos_producto ON movimientos_stock (producto_id, fecha DESC);
