# Propuesta de std/crypto

La primera versión prioriza operaciones completas delegadas a bibliotecas
mantenidas. Para el prototipo en C se propone evaluar libsodium y un proveedor
TLS con verificación de identidad. La selección de dependencias sigue abierta.

| API tentativa | Contrato |
| --- | --- |
| random.bytes(32)? | Obtiene 32 bytes de un generador criptográfico. |
| hash.sha256(data) | Devuelve un resumen de 32 bytes para comprobar contenido. |
| password.hash(secret).await? | Produce un registro codificado con algoritmo, parámetros y sal. |
| password.verify(record, secret).await? | Devuelve bool para coincidencia y un error si la operación falla. |
| SecretKey.generate()? | Crea una clave opaca para cifrado autenticado. |
| key.seal(data)? | Genera el nonce internamente y entrega un paquete autenticado. |
| key.open(packet)? | Entrega los bytes tras verificar la autenticidad del paquete. |

## Contraseñas

```ts
import { password } from "std/crypto";

let record = password.hash(secret).await?;
let valid = password.verify(record, candidate).await?;
```

Evaluar Argon2id con límites de memoria y concurrencia. Ejecutar el trabajo
en un grupo acotado para que una llamada local deje avanzar otras tareas.
Probar una operación needsRehash(record) para actualizar parámetros tras
un acceso correcto. Definir cómo representar secretos para evitar que
console, JSON, trazas o assert muestren su contenido por defecto.

## Cifrado de mensajes

```ts
import { SecretKey } from "std/crypto";

let key = SecretKey.generate()?;
let packet = key.seal(data)?;
let original = key.open(packet)?;
```

El paquete debe identificar su formato, incluir el nonce y la etiqueta de
autenticación y permitir verificar los metadatos relevantes. Queda por
elegir un formato estándar y un proveedor que gestione los nonces. Para
archivos grandes evaluar una API específica de cifrado por secuencias.
Para conexiones de red usar [std/tls](red.md).

## Decisiones pendientes

- Probar si SecretKey merece tipos distintos para cifrado y firma.
- Separar firma y verificación de mensajes del resumen de contenido.
- Definir qué garantías ofrece el runtime al liberar memoria con secretos.
- Decidir cómo distribuir el proveedor nativo al ejecutar scripts en otra plataforma.

Referencias de diseño de libsodium sobre [aleatoriedad](https://doc.libsodium.org/generating_random_data),
[contraseñas](https://doc.libsodium.org/password_hashing/default_phf)
y [cifrado autenticado](https://doc.libsodium.org/secret-key_cryptography/secretbox).
