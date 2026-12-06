-- Código de recuperación del PIN de administrador y registro de cambios de precio.

-- Un único código para el negocio (fila 1). Se guarda cifrado con Argon2 y
-- se borra al usarlo: es de un solo uso.
CREATE TABLE recuperacion (
    id          SMALLINT    PRIMARY KEY CHECK (id = 1),
    codigo_hash TEXT        NOT NULL,
    creado_en   TIMESTAMPTZ NOT NULL DEFAULT now(),
    creado_por  BIGINT      REFERENCES usuarios(id)
);

-- Cada cambio del precio de venta de un producto: antes, después, quién y cuándo.
CREATE TABLE cambios_precio (
    id              BIGSERIAL   PRIMARY KEY,
    producto_id     BIGINT      NOT NULL REFERENCES productos(id),
    precio_anterior BIGINT      NOT NULL,
    precio_nuevo    BIGINT      NOT NULL,
    usuario_id      BIGINT      REFERENCES usuarios(id),
    fecha           TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX cambios_precio_fecha ON cambios_precio (fecha DESC);
CREATE INDEX cambios_precio_producto ON cambios_precio (producto_id, fecha DESC);
