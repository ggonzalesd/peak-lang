# Networking and supporting libraries

Cauce API proposal focused on transport, server and router integration. Names and signatures are tentative. Each snippet stands alone.

## std/bytes and std/io

Use u8[N] for fixed headers, u8[] for variable messages and Slice<u8> for buffer regions. Try bytes.utf8(text) for encoding and bytes.decodeUtf8(data)? for validation and decoding. Indicate byte order explicitly with operations such as bytes.readU16BE(header)?. Distinguish incomplete reads from zero.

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

Multiple interface inheritance awaits approval. With a nonempty buffer, read returns zero at EOF. writeAll completes or fails after possibly sending a prefix. close releases local resources and tolerates repeated calls. Protocols with a final handshake need another async operation. Receiver mutation permissions and exclusion of concurrent buffer writes during reads remain open.

## std/time

Try Duration literals 250ms and 5s, Instant for monotonic elapsed time and Timestamp for system time. sleep accepts Duration. At timeout request cancellation and await cleanup. A nocancel scope can delay completion. Decide how to handle success during that wait.

## std/net

IpAddress holds IPv4 or IPv6. SocketAddress adds a u16 port. dns.lookup(host).await? returns candidates. TcpStream.connect accepts a name or address and a port. TcpStream covers outbound connections and those accepted by TcpListener.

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

This server handles clients serially. TCP delivers ordered bytes. lines splits messages at newlines and should support a line length limit. Binary protocols use read.

```ts
from "std/net" import { UdpSocket };

using socket = UdpSocket.bind("127.0.0.1", port: 9000).await?;
for await? packet in socket.datagrams() {
    socket.sendTo(packet.data, packet.from).await?;
}
```

Datagram owns data: u8[] and includes from: SocketAddress. Message boundaries survive and empty datagrams are valid. receiveInto with mut Slice<u8> must report truncation. UDP allows loss and reordering. HTTP/3 would require QUIC.

## std/url

Try Url.parse(text)? and Url.resolve(base, relative)?. Preserve the original encoded path. Split before decoding each segment. /files/a%2Fb contains two nonempty segments, files and a/b. Preserve repeated parameters such as tag=a&tag=b in order.

## std/tls

tls.accept(stream, config).await? produces a TlsStream implementing Duplex. tls.connect(stream, serverName: host).await? checks the trust chain and server identity against the requested name. Keep the name after DNS resolution. Define ownership transfer at TLS startup and close on handshake failure. Use a maintained TLS library.

## std/http and external routers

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

The proposed caux/router package owns routes, parameters, middleware and request context. The bound app.handle method retains its instance. Request exposes method, URL, headers and a streaming body. Response contains status, headers and body. Applications control how their errors become responses.

### Application errors in caux/router

Based on the [error conversion proposal](language.md#proposed-conversions-with-from-and-into).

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
        .Database(db) => Response.text("Internal error", status: 500),
    };
});
```

loadProduct can fail with SqlError. The ? in find converts it to ApiError.Database. ProductError would need its own From. The get adapter catches ApiError and delivers it to the instance handler at request time. The generic parameter fixes onError's type before route registration, so `app.onError((err, ctx) => ...)` infers ApiError. Routes can precede onError because lookup happens per request. Initially get requires route errors to belong to the router type. If find only declares SqlError, use ? in an adapter returning `Product ! ApiError`. Infallible routes work too. Use `Router<ProductError | SqlError>` to group errors without conversion.

### Typed request context in caux/router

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

The constructor infers AppState. Each request gets a distinct context containing ctx.request and access to the same ctx.app. Shared state must obey concurrency rules for parallel requests. Fallible route operations propagate ApiError through the appropriate conversions.

provide returns a group whose context includes the literal name and provider success type. Each group request obtains a session, exposed on success. Using ctx.session in /health fails compilation. If requireUser fails, skip the route and pass the base context to the global handler. A group onError registered after provide can use the session for subsequent failures.

Investigate comptime context extension, ordering of use and onError to observe the final response, and completion or cancellation notifications for streamed bodies.

### Transport

serve accepts exactly one of port and listener. For connections accepted by scripts, HTTP/1.1 accepts any ordered Duplex including TCP, TLS and in-memory test transports.

```ts
let client = listener.accept().await?;
let secure = tls.accept(client, config).await?;
http.serveConnection(secure, handle).await?;
```

serveConnection owns cleanup on completion, failure and cancellation. One connection can handle multiple requests. HTTP clients should also accept open transports. Try http.get(url).await? and incremental body reads for short scripts.

## std/ws

Offer WebSocket.connect(url).await? and an async iterator of Text(string) and Binary(u8[]) messages. Try explicit HTTP/1.1 upgrade. After acceptance WebSocket takes over closing, HTTP stops reading and passes along prefetched bytes. This exception to serveConnection cleanup needs a verifiable transfer rule. Limit complete message sizes including fragmented messages.
