# Red y bibliotecas de soporte

Diseño de API para Cauce. La integración entre transporte, servidor y
router es el criterio de diseño. Los nombres y las firmas se prueban aquí
como propuestas. Los ejemplos son fragmentos independientes.

## std/bytes y std/io

Usar u8[N] para cabeceras fijas, u8[] para mensajes de tamaño variable
y Slice<u8> para regiones de un búfer. Probar bytes.utf8(text) para codificar
y bytes.decodeUtf8(data)? para validar y decodificar. Para enteros, indicar
el orden de bytes en la operación, por ejemplo bytes.readU16BE(header)?.
Una lectura incompleta debe distinguirse de un entero de valor cero.

```ts
interface AsyncReader {
    async fn read(buffer: mut Slice<u8>) -> int ! IoError;
}

interface AsyncWriter {
    async fn writeAll(data: Slice<u8>) -> void ! IoError;
    async fn flush() -> void ! IoError;
}

interface Duplex extends AsyncReader, AsyncWriter {
    fn close() -> void;
}
```

La herencia múltiple de interfaces en este ejemplo queda por aprobar.
Con un búfer no vacío, read entrega cero al llegar al final. writeAll
completa la escritura o falla, posiblemente tras enviar una parte.
close libera el recurso local y admite llamadas repetidas. Para terminar
un protocolo con intercambio final de mensajes se necesita una operación
asíncrona adicional. Queda por definir el permiso de mutación del receptor
y cómo impedir escrituras concurrentes sobre un búfer durante una lectura.

## std/time

Probar Duration con literales 250ms y 5s, Instant para medir tiempo transcurrido
con reloj monotónico y Timestamp para fechas del reloj del sistema.
sleep recibe Duration. Para el timeout de una tarea, solicitar cancelación
al vencer el plazo y esperar la limpieza. Un scope nocancel puede retrasar
la devolución. Queda por decidir el resultado si la operación termina con
éxito durante esa espera.

## std/net

IpAddress representa una dirección IPv4 o IPv6. SocketAddress añade el
puerto u16. dns.lookup(host).await? devuelve direcciones candidatas.
TcpStream.connect acepta un nombre o dirección y un puerto. El mismo
TcpStream sirve para conexiones salientes y aceptadas por TcpListener.

```ts
from "std/net" import { TcpListener };
from "std/http" import { http, Request, Response };

fn health(req: Request) -> Response {
    return Response.text("OK");
}

using server = TcpListener.bind("127.0.0.1", port: 8080).await?;
for await? client in server.incoming() {
    http.serveConnection(client, health).await?;
}
```

Este servidor procesa clientes en serie. TCP entrega bytes ordenados.
lines delimita mensajes por salto de línea. La biblioteca debe permitir
limitar la longitud de una línea. Para protocolos binarios se usa read.

```ts
from "std/net" import { UdpSocket };

using socket = UdpSocket.bind("127.0.0.1", port: 9000).await?;
for await? packet in socket.datagrams() {
    socket.sendTo(packet.data, packet.from).await?;
}
```

Datagram contiene from: SocketAddress y data: u8[] con almacenamiento propio.
Cada mensaje mantiene sus límites. Un datagrama vacío es válido. La variante
receiveInto con mut Slice<u8> debe indicar el truncamiento. UDP permite pérdida
y reordenamiento. Para HTTP/3 haría falta un transporte QUIC.

## std/url

Probar Url.parse(text)? y Url.resolve(base, relative)?. Conservar la ruta
codificada original. Dividir por separadores antes de decodificar cada
segmento. En /files/a%2Fb hay dos segmentos con contenido, files y a/b.
Preservar parámetros repetidos como tag=a&tag=b y su orden.

## std/tls

tls.accept(stream, config).await? produce un TlsStream que cumple Duplex.
Para el cliente, tls.connect(stream, serverName: host).await? comprueba
la cadena de confianza y la identidad del servidor con el nombre solicitado.
Conservar ese nombre aunque DNS ya lo haya convertido en dirección IP.
Definir transferencia del transporte al iniciar TLS y cierre si falla
la negociación. Usar una biblioteca TLS mantenida.

## std/http y routers externos

```ts
from "std/net" import { TcpListener };
from "std/http" import { http, Request, Response };
from "caux/router" import { Router };
from "std/assert" import { assert };

let app = Router.new();
app.get("/health", ctx => Response.text("OK"));

let req = Request.new("GET", "/health");
let res = app.handle(req).await?;
assert(res.status == 200);

using listener = TcpListener.bind("127.0.0.1", port: 8080).await?;
http.serve(app.handle, listener: listener).await?;
```

caux/router es una biblioteca propuesta. El método ligado app.handle conserva
la instancia. Las rutas, los parámetros, el middleware y el contexto de
cada petición pertenecen al paquete. Request expone método, URL, cabeceras
y un cuerpo que se puede leer por partes. Response incluye estado, cabeceras
y cuerpo. La aplicación decide cómo convertir sus errores en respuestas.

### Errores de aplicación en caux/router

Propuesta basada en las [conversiones de errores](lenguaje.md#propuesta-de-conversiones-con-from-e-into).

```cau
enum ApiError {
    Product(ProductError),
    Database(SqlError),
}

impl From<SqlError> for ApiError {
    fn from(err: SqlError) -> ApiError {
        return ApiError.Database(err);
    }
}

async fn find(@path id: ProductId) -> Product ! ApiError {
    return loadProduct(id).await?;
}

let app = Router<ApiError>.new();
app.get("/products/{id}", find);
app.onError((err: ApiError, ctx) => {
    return match err {
        .Product(product) => handleProductError(product),
        .Database(db) => Response.text("Error interno", status: 500),
    };
});
```

Aquí loadProduct puede fallar con SqlError. El ? de find lo convierte
en ApiError.Database. Si también devuelve ProductError, hace falta definir
From para ese caso. El adaptador de get captura el ApiError resultante y
lo entrega al manejador registrado en la instancia al atender la petición.
El parámetro genérico fija el tipo de onError antes de registrar las rutas.
Por eso en `app.onError((err, ctx) => ...)` se infiere ApiError. El router puede
registrar las rutas antes que onError, ya que consulta el manejador al
atender la petición. Para este primer diseño, get exige que los errores
de la ruta estén incluidos en el tipo del router. Si find declara solo
SqlError, la conversión debe hacerse en una función adaptadora con
retorno `Product ! ApiError` que use ?.
También se admiten rutas infalibles. Para agrupar errores sin transformarlos
se puede usar `Router<ProductError | SqlError>`.

### Contexto tipado por petición en caux/router

```cau
struct AppState {
    db: Pool,
    config: Config,
    log: Logger,
}

async fn requireUser(ctx: Context<AppState>) -> Session ! ApiError {
    let token = bearerToken(ctx.request)?;
    return ctx.app.db.findSession(token).await?;
}

let state = AppState.new(db, config, log);
let app = Router<ApiError>.new(state);
app.onError((err, ctx) => {
    ctx.app.log.error(ctx.request.method, err);
    return handleApiError(err);
});

app.get("/health", async (ctx) => {
    ctx.app.db.ping().await?;
    return Response.text("OK");
});

let account = app.group("/account").provide("session", requireUser);
account.get("/me", ctx => Response.json(ctx.session.user.profile));
```

El constructor infiere AppState. Cada petición recibe un contexto propio
con ctx.request y acceso al mismo ctx.app. Si se procesan peticiones en
paralelo, el estado compartido debe cumplir las reglas de concurrencia.
Se presupone que las operaciones fallables de las rutas propagan ApiError
mediante las conversiones correspondientes.

provide devuelve un grupo cuyo contexto incluye el nombre literal y el
tipo de éxito del proveedor. La sesión se obtiene para cada petición al
grupo y solo se expone tras el éxito. Usar ctx.session en /health es un
error de compilación. Si falla requireUser, se omite la ruta y el manejador
global recibe el contexto base. Un onError del grupo posterior a provide
puede usar la sesión al manejar fallos posteriores a su creación.

Queda por probar cómo expresar la extensión del contexto con comptime,
cómo ordenar use y onError para observar la respuesta final y cómo
notificar el fin o cancelación de un cuerpo enviado por partes.

### Transporte

serve acepta port o listener de forma excluyente. Para una conexión que
el script ya aceptó, HTTP/1.1 admite cualquier Duplex ordenado, incluidos
TCP, TLS y un transporte en memoria para pruebas.

```ts
let client = listener.accept().await?;
let secure = tls.accept(client, config).await?;
http.serveConnection(secure, handle).await?;
```

serveConnection asume el cierre al terminar la conexión, incluso por error
o cancelación. Una conexión puede atender varias peticiones. El cliente
HTTP también debería aceptar un transporte abierto. Para scripts cortos
probar http.get(url).await? y lectura incremental del cuerpo.

## std/ws

Ofrecer WebSocket.connect(url).await? y un iterador asíncrono de mensajes
Text(string) y Binary(u8[]). Probar un cambio de protocolo explícito desde
HTTP/1.1. Tras aceptar el cambio, WebSocket asume el cierre de la conexión
y HTTP deja de leerla. Entregar también los bytes ya leídos por adelantado.
Esta excepción al cierre normal de serveConnection requiere una regla de
transferencia que se pueda verificar. Limitar el tamaño de mensajes completos,
incluidos los que llegan fragmentados.
