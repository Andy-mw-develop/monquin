-- Usuarios (empleados) con PIN y registro de quién hace cada operación.

CREATE TABLE usuarios (
    id            BIGSERIAL   PRIMARY KEY,
    nombre        TEXT        NOT NULL,
    pin_hash      TEXT        NOT NULL,                 -- Argon2, nunca el PIN en claro
    rol           TEXT        NOT NULL CHECK (rol IN ('admin', 'empleado')),
    activo        BOOLEAN     NOT NULL DEFAULT TRUE,
    creado_en     TIMESTAMPTZ NOT NULL DEFAULT now(),
    ultimo_acceso TIMESTAMPTZ
);
-- El nombre solo debe ser único entre usuarios activos (sin distinguir mayúsculas).
CREATE UNIQUE INDEX usuarios_nombre_activo ON usuarios (lower(nombre)) WHERE activo;

-- Quién vendió y quién anuló cada ticket. Los tickets anteriores quedan sin usuario.
ALTER TABLE tickets
    ADD COLUMN usuario_id  BIGINT REFERENCES usuarios(id),
    ADD COLUMN anulado_por BIGINT REFERENCES usuarios(id);

-- Quién hizo cada movimiento de stock.
ALTER TABLE movimientos_stock ADD COLUMN usuario_id BIGINT REFERENCES usuarios(id);

-- Para los informes de productos más vendidos.
CREATE INDEX ticket_lineas_producto ON ticket_lineas (producto_id);
