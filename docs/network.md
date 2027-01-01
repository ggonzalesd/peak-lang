# Network

The design of `std/net` and `std/http`, agreed on 31-12-2026. Ready: what goes before them, which is
tuples in a `match`, `join_all`, SIGTERM and [std/bytes](../README.md#stdbytes). Then, in this
order: `std/net`, the HTTP server, HTTPS and the client, and a small backend in `examples/projects`.

## std/net

```peak
using listener = TcpListener.bind("127.0.0.1", 8080).await?;
for stream.await? in listener { ... }

using stream = TcpStream.connect("localhost", 6379).await?;
stream.write_text("PING\r\n").await?;
let answer = stream.read(1024).await?;      // No bytes at the end.
```

- A `TcpListener` can go to parallel tasks, as a `Channel`. Each connection goes to one of them, and
  stays in that thread.
- `connect` waits 30 seconds at most. `read` has no limit unless it gets a `timeout`, because a
  chat can be silent for hours.
- `write` ends when the system takes the bytes, not when the other side has them.
- `stream.finish()` says that nothing else will be sent, and `read` goes on. `stream.abort()` cuts
  the connection. `stream.remote` and `stream.local` are the addresses.

The options of a socket are parameters with a name:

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

Later: sockets of Unix, UDP, `TCP_FASTOPEN`, `MSG_PEEK` and TTL. There is no option by its number,
because they change in each system.

Inside: `mio` and `socket2`, after measuring. The event loops already move between threads, and Tokio
would bring a second scheduler. The names of hosts are for the system, in the threads of the files.

## std/http

```peak
async fn handle(request: Request) -> Response ! AppError { ... }
fn on_error(error: AppError, request: Request) -> Response { ... }

http.serve(listener, http.on_error(handle, on_error)).await?;
http.serve(listener, health).await?;        // One that cannot fail.
```

- `serve` only takes a function that cannot fail, so nobody forgets an error, and there is no
  hidden 500. `http.on_error` makes one from a function that can.
- Each connection is a task. The limits of size, time and connections are parameters. Receiving a
  request takes 30 seconds at most.
- A bug stops its thread. With parallel workers the others go on, and the program decides if it
  starts that one again.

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
