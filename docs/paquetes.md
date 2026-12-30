# Paquetes, workspaces e importación dinámica

Propuesta de diseño. Un paquete declara sus dependencias en cauce.toml.
Un workspace agrupa paquetes y comparte un cauce.lock. La caché global
almacena contenido. Cada import se resuelve desde el paquete que lo declara.

## Ejemplo de repositorio

```text
shop/
  cauce.toml
  cauce.lock
  apps/api/cauce.toml
  apps/api/src/main.cau
  shared/cauce.toml
  packages/users/cauce.toml
  packages/users/src/lib.cau
```

En la raíz se descubren los miembros y se define un registro con nombre.

```toml
[workspace]
members = ["apps/*", "packages/*"]

[registries.company]
url = "https://packages.example.com"
```

En apps/api/cauce.toml se eligen los nombres visibles para el script.

```toml
[package]
name = "api"
version = "0.1.0"

[aliases]
"@" = "./src"

[dependencies]
users = { workspace = "users", version = "1.0.0" }
log = { package = "structured-log", version = "2.0.3" }
router = { github = "some/router", tag = "v3.4.0" }
reports = { git = "https://git.example.com/team/reports.git", branch = "release" }
auth = { registry = "company", package = "auth-client", version = "3.0.0" }
shared = { path = "../../shared" }
```

La referencia workspace exige un miembro local compatible. Si falta o su
versión difiere, la instalación indica el conflicto. Rechazar nombres de
miembros duplicados. En paquetes publicados, resolver la referencia local
a la versión publicada del miembro al preparar la distribución.

En packages/users/cauce.toml se declara una versión distinta de la misma
biblioteca. Los nombres de importación son locales a cada paquete.

```toml
[package]
name = "users"
version = "1.0.0"

[exports]
"." = "./src/lib.cau"

[dependencies]
log = { package = "structured-log", version = "2.0.0" }
```

```ts
import { User } from "users";
import { log } from "log";
import { Config as AppConfig } from "@/config.cau";
```

El import de log en api recibe 2.0.3 y el mismo import en users recibe
2.0.0. std/ queda reservado. ./ y ../ parten del archivo importador.
Los alias parten del directorio del manifiesto que los declara. Probar
export explícito y subrutas públicas en exports. Una ruta privada de un
paquete externo queda fuera de su API.

## Resolución, caché y distribución

Probar versiones exactas inicialmente. Un número como "2.0.3" selecciona el
registro oficial. Para Git elegir una sola referencia entre tag, branch y rev.
Para archivos remotos explorar url con HTTPS o FTPS y digest fijado.

| Lugar | Contenido |
| --- | --- |
| cauce.toml | Fuentes, nombres y versiones solicitadas |
| cauce.lock | Decisiones por paquete importador, fuente, versión o commit exacto, digest y dependencias transitivas |
| .cauce/modules/ | Índice local regenerable de módulos resueltos |
| Caché global | Índice por fuente y objetos inmutables por digest |
| vendor/ | Copia opcional y transportable de las dependencias fijadas |

Ejemplo esquemático del índice global. Cada entrada apunta a un objeto.

```text
registry/official/structured-log/2.0.0
registry/official/structured-log/2.0.3
registry/company/structured-log/2.0.3
git/<id-del-repositorio>/<commit>/<subdirectorio>
objects/<digest>
```

Para Git, conservar la URL canónica y la referencia solicitada en el lock.
Una rama puede avanzar sin cambiar la versión declarada en el repositorio.
La identidad de resolución incluye la fuente y el grafo de dependencias.
Compartir bytes idénticos permite ahorrar disco aunque la resolución difiera.
Una dependencia path o workspace usa el árbol local editable.

Probar cauce install para resolver y preparar módulos, cauce update para
renovar las referencias fijadas y cauce vendor para reunir las fuentes
externas. En modo offline verificar vendor o la caché contra el lock y
fallar si falta contenido. Un proyecto portable debe incluir también sus
dependencias locales. Evitar rutas absolutas de la máquina en el lock.

## Configuración del usuario

Ejemplo de configuración global con ruta ilustrativa. Resolver su ubicación
mediante os.configDir("cauce") y guardar descargas en os.cacheDir("cauce").

```toml
[registries.company]
url = "https://packages.example.com"

[tools]
formatter = { package = "cauce-format", version = "1.0.0" }
```

La sección tools registra ejecutables instalados para el usuario. Cada
herramienta tiene su propio grafo fijado. Para scripts sueltos explorar
un perfil global de dependencias activado explícitamente. En proyectos,
resolver solo lo declarado. Si un registro global y el lock discrepan sobre
el origen, exigir una actualización explícita. Definir aún el almacenamiento
de credenciales y la configuración por plataforma.

## Importaciones dinámicas

```ts
let reports = import("reports").await?;
let report = reports.build(data)?;
```

El ejemplo presupone un paquete reports que exporta build. Con un literal
el compilador conoce el módulo y comprueba sus exportaciones. La operación
puede aplazar la carga hasta ejecutar la rama. Resolver con el mismo lock
que el import estático. Instalar las dependencias antes de ejecutar el script.

Para nombres conocidos solo al ejecutar, probar una interfaz estructural.

```ts
interface Plugin {
    fn name() -> string;
}

let plugin = import<Plugin>(selected).await?;
console.log(plugin.name())?;
```

La biblioteca debe exportar una función name compatible. Probar errores
ModuleError.UnknownModule y ModuleError.IncompatibleExport. Para ejecutables
autocontenidos, exigir un conjunto declarado de candidatos que el compilador
pueda empaquetar. Quedan pendientes los ciclos, el tratamiento de fallos de
inicialización y la identidad de un módulo cuando dos tareas lo cargan a la vez.

## Casos de revisión

- Instalar dos versiones de log en el mismo workspace y verificar su
  resolución desde cada paquete.
- Quitar el miembro users y comprobar que el diagnóstico señala su manifiesto.
- Cambiar la rama release en origen y comprobar que el lock conserva el commit.
- Copiar el workspace con vendor a otra máquina y probarlo sin caché ni red.
- Cargar un plugin con una firma incompatible y comprobar el error tipado.
