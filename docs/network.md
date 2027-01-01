# Network

The design of `std/net` and `std/http`, agreed on 31-12-2026. Ready: what goes before them, which is
tuples in a `match`, `join_all`, SIGTERM and [std/bytes](../README.md#stdbytes), `std/net`, patterns inside
patterns, `process.signals` and the HTTP server. Then, in this
order: the client without TLS, and a small backend in `examples/projects`.

## std/net

Ready: see [std/net](../README.md#stdnet). The options of a socket are parameters with a name:

| In C | In Peak |
| --- | --- |
| `TCP_NODELAY` | `no_delay`, which is `true` |
| `SO_KEEPALIVE`, `TCP_KEEPIDLE` | `keep_alive`, in milliseconds. Off |
| `SO_REUSEADDR` | Always in Linux, to start a server again at once |
| `SO_REUSEPORT` | `reuse_port`, for several processes |
| `listen(backlog)` | `backlog` |
| `IPV6_V6ONLY` | `only_ipv6` |
| `bind` before `connect` | `from` |
| `SO_RCVBUF`, `SO_SNDBUF` | `receive_buffer`, `send_buffer`. The system decides |
| `SO_LINGER` with 0 | `abort()` |

Later: sockets of Unix, UDP, `TCP_FASTOPEN`, `MSG_PEEK` and TTL. There is no option by its number,
because they change in each system.

Measured in this computer, with a server that gives the same short answer and 64 connections: 78,000
answers per second with one thread, 163,000 with 4 and 201,000 with 8. Node gives 162,000.

## std/http

### The server

Ready: see [std/http](../README.md#stdhttp).

```peak
async fn handle(request: Request) -> Response ! AppError { ... }
fn on_error(error: AppError, request: Option<Request>) -> Response { ... }

http.serve(listener, handle, on_error, max_body: 1_048_576).await?;
```

- There is one way for errors. `AppError` is the enum of the program, with `From<HttpError>`. A
  request that is not valid HTTP becomes one with that `From` and goes to the same `on_error`, without
  a request. `HttpError` has `to_response()`, with 400, 408, 413 or 431. A program without errors of
  its own uses `HttpError`.
- `Request` has `method`, `path`, `query`, `headers` and `remote`. Its body arrives when the program
  asks: `text()`, `json<T>()`, `bytes()` and `chunks()`.
- `Response` has `text`, `html`, `json`, `bytes`, `empty`, `redirect`, `stream`, `stream_text` and `events`, which is
  SSE and sends a comment from time to time so that no proxy cuts it.
- `Headers` does not tell capital letters apart. `headers["content-type"]` is an Option and
  `all("set-cookie")` has every value.
- Limits in the signature: `max_body` 1 MiB, `max_headers` 16 KiB, `max_connections` 10,000,
  `receive_timeout` 30 s and `idle_timeout` 60 s, for a connection that waits for its next request.
- If the client leaves, nothing is cancelled. `request.is_closed()` tells it, and
  `request.closed().await` waits for it.
- Only the headers of the protocol are added: `Content-Length` or `Transfer-Encoding`, `Date` and
  `Connection`.
- Each connection is a task, and serves one request after another (keep-alive). A bug stops its thread.
  With parallel workers the others go on, and the program decides if it starts that one again.
- An `Upgrade` gives the `TcpStream` and the bytes that were already read, for `extra/ws`.

Closing in order belongs to three modules. `serve` ends when the listener is closed and the requests in
course have their answer, and it knows nothing about signals:

```peak
using signals = process.signals([Signal.Interrupt, Signal.Terminate]);
let server = http.serve(listener, handle, on_error);

signals.next().await;
listener.close();
timeout(server, 10_000).await??;
```

Without `signals`, Ctrl+C and SIGTERM cancel everything, as today.

### The client

```peak
let response = http.get("https://api.com/users/3", timeout: 5000).await?;
let user = response.json<User>()?;

using response = http.open(url).await?;
for chunk.await? in response.chunks() { ... }
```

- A status of 400 or more is an error, `HttpError.Status(response)`, as the exit code of
  `process.run`.
- `timeout` is 30 seconds. In `get` it is for everything. In `open`, for the headers, and then for
  each part.

Inside: `httparse` for the headers and `rustls` with the certificates of the system. HTTP/1.1 first.
Later: cookies, gzip, HTTP/2, WebSocket and the router, in `extra/`.

## Older ideas for extra/router

Not agreed yet. Their syntax is older than the language.

### Application errors in extra/router

Based on the [error conversion proposal](language.md#proposed-conversions-with-from-and-into).

```peak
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

### Typed request context in extra/router

```peak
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

## extra/ws

Offer WebSocket.connect(url).await? and an async iterator of Text(string) and Binary(u8[]) messages. Try explicit HTTP/1.1 upgrade. After acceptance WebSocket takes over closing, HTTP stops reading and passes along prefetched bytes. This exception to serveConnection cleanup needs a verifiable transfer rule. Limit complete message sizes including fragmented messages.
