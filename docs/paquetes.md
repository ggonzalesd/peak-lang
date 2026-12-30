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

## Catálogos del workspace

En el manifiesto raíz, un catálogo centraliza las fuentes y versiones
preferidas. Un catálogo con nombre permite mantener dos líneas de versiones.

```toml
[catalog]
log = { package = "structured-log", version = "2.0.3" }
router = { github = "some/router", tag = "v3.4.0" }

[catalogs.legacy]
log = { package = "structured-log", version = "2.0.0" }
```

En api se pueden sustituir las entradas log y router del ejemplo anterior.

```toml
[dependencies]
log = "catalog:"
router = "catalog:"
```

En users, declarar `log = "catalog:legacy"` dentro de dependencies.
Probar `audit = { catalog = "default", key = "log" }` para elegir otro
alias local. Reservar default para el catálogo principal. Cada referencia
debe existir y resolver una fuente concreta. Evitar referencias recursivas
entre catálogos. Al publicar, sustituir las referencias por especificaciones
portables. El lock conserva la fuente y la revisión resultantes.

Declarar una entrada en el catálogo la hace elegible para los miembros.
Solo quienes la incluyen en dependencies obtienen permiso para importarla.

## Sintaxis de imports en revisión

```ts
from "users" import { User, findUser as find };
import "reports" as reports;
```

Probar from primero para símbolos concretos e import con as para el espacio
de nombres completo. En ambos casos se consultan las exportaciones públicas.
El mismo archivo puede importar dos versiones mediante nombres locales
diferentes en dependencies. Mantener la sintaxis anterior en los ejemplos
históricos hasta elegir una forma canónica. Evitar admitir ambas formas
de importar símbolos si solo cambia el orden de las palabras.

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

### Selección de módulos desde un script

```ts
async fn loadReporter(compact: bool) -> Reporter ! ModuleError {
    if compact {
        return import("report-mini").await?;
    }
    return import("report-full").await?;
}
```

Los dos nombres literales permiten comprobar la interfaz Reporter antes
de ejecutar el script. Solo se carga la alternativa elegida. Un build
portable incluye ambas. Para nombres arbitrarios queda abierta la propuesta
de comprobar una interfaz al cargar. Aplazar la inferencia de uniones de
módulos a partir del flujo de variables.

### Límites de la carga

El contexto de resolución es el paquete del archivo que contiene import().
Un nombre dinámico de paquete debe corresponder a una dependencia directa
declarada y resuelta, con las mismas restricciones de exports que una
importación estática. Una entrada de la caché global, una dependencia de
otro miembro o un nombre del catálogo por sí solos no conceden acceso.

Una dependencia declarada puede proceder de Git o de un registro remoto.
La instalación obtiene sus archivos. Si faltan al ejecutar, proponer un
diagnóstico que indique cómo restaurarlos con cauce install. Rechazar URLs
arbitrarias en import() y evitar descargas implícitas. Para scripts sueltos
queda abierta una declaración de dependencias integrada en el archivo.

## Casos de revisión

- Instalar dos versiones de log en el mismo workspace y verificar su
  resolución desde cada paquete.
- Quitar el miembro users y comprobar que el diagnóstico señala su manifiesto.
- Cambiar la rama release en origen y comprobar que el lock conserva el commit.
- Copiar el workspace con vendor a otra máquina y probarlo sin caché ni red.
- Cargar un plugin con una firma incompatible y comprobar el error tipado.


## Ejecución de scripts y build opcional

El flujo principal es `cauce app.cau`. El runtime resuelve el grafo,
comprueba tipos y ejecuta el script sin exigir un artefacto previo.
Probar una caché de bytecode por módulo con invalidación según el contenido,
las interfaces importadas, las entradas de comptime, la configuración
y la versión del compilador. El script de entrada admite .await y return
según las [reglas de scripts](scripts.md).

| Comando propuesto | Resultado |
| --- | --- |
| cauce app.cau | Ejecuta el archivo directamente |
| cauce check app.cau | Comprueba el programa sin ejecutar las instrucciones del script |
| cauce build app.cau -o app.cb | Empaqueta bytecode y módulos para un runtime compatible |
| cauce app.cb | Ejecuta el paquete con Cauce instalado |
| cauce build app.cau --compile -o app | Variante futura que incluye el runtime para una plataforma concreta |

El paquete .cb multimódulo exige evolucionar el [formato CAU1](../README.md).
Definir compatibilidad de versiones, recursos y dependencias nativas antes
de prometer portabilidad entre sistemas. Los modos de ejecución deben
conservar las mismas reglas de importación, tipos, errores y cierre de recursos.

## Módulos nativos y bibliotecas C

Propuesta de dos vías de integración. El script importa el paquete por su
nombre habitual. El autor elige cómo conectarlo con C.

- `native fn` usa la API C versionada de Cauce. La firma pública describe
  los tipos, los errores y los recursos gestionados por using.
- `extern fn` declara un símbolo de una biblioteca existente según la ABI
  de C de la plataforma. El autor del adaptador declara la firma exacta,
  gestiona la memoria y traduce los códigos de error a errores de Cauce.

```cau
pub enum ImageError {
    InvalidSize,
    InvalidData,
    OutOfMemory,
}

pub native fn resize(data: Bytes, width: u32, height: u32)
    -> Bytes ! ImageError;
```

El autor genera pixels.h y el adaptador desde esta interfaz. GCC comprueba
la firma de la implementación al incluir el encabezado generado.

```c
#include "pixels.h"

CauStatus pixels_resize(CauCall *call, CauBytesView data,
                        uint32_t width, uint32_t height) {
    if (width == 0 || height == 0) {
        return pixels_fail(call, IMAGE_ERROR_INVALID_SIZE);
    }
    return resize_image(call, data, width, height);
}
```

resize_image pertenece al paquete. La vista se toma prestada hasta el fin
de la llamada. El adaptador entrega el resultado o error mediante CauCall.
El primer alcance incluye funciones síncronas, enteros de ancho fijo, bool,
string, Bytes, errores tipados y recursos con cierre mediante using.
Quedan pendientes las tareas asíncronas y las llamadas desde otros hilos.

cauce check lee las firmas sin ejecutar el módulo. El gestor selecciona
el binario por sistema, arquitectura y ABI de plataforma. Para native fn,
el cargador comprueba la versión de la API y la correspondencia entre
la interfaz y el adaptador antes de invocar las funciones. Un runtime nuevo
puede cargar módulos anteriores mientras soporte su versión de la API.
Para extern fn queda a cargo del autor verificar la firma del símbolo.

El script y el paquete .cb usan el mismo cargador. La primera propuesta de
build copia las bibliotecas junto al artefacto para la plataforma de destino.
Quedan por definir el manifiesto de binarios y la sintaxis de enlace de extern.

### Tipos nativos y SDK de Cauce

El SDK propone `#include <cau/cau.h>` como entrada pública. El runtime
entrega al módulo una tabla de funciones versionada al cargarlo. El autor
puede registrar funciones manualmente o usar el adaptador generado.

```cau
pub extern type Image {
    static native fn open(path: string) -> Image ! ImageError;
    native fn width() -> u32 ! ImageError;
    native fn close() -> void ! ResourceError;
}

pub extern struct Pixel {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

using async image = Image.open("photo.png")?;
let readWidth = image.width;
let width = readWidth()?;
```

Image es opaco. Se aplican las reglas de métodos de las clases. open se
invoca sin instancia, image.width conserva el receptor e Image.width(image)
lo recibe explícitamente. El adaptador obtiene el recurso del receptor.

La asignación comparte el estado de cierre. close es idempotente y libera
el recurso una sola vez, incluso si using vuelve a cerrarlo. Se propone
que width devuelva ImageError.Closed al usar una referencia o método ligado
tras el cierre.

Si hay operaciones en curso, el cierre manual devuelve ResourceError.Busy
y deja el recurso abierto para poder reintentar. Si ya está cerrado,
close devuelve éxito. La comprobación de uso y el cierre deben ser atómicos
respecto al inicio de otras operaciones.

Para recursos concurrentes, using async reserva el cierre al salir del
bloque, impide nuevas operaciones y espera a que terminen las activas antes
de liberar el recurso. La espera suspende la tarea y permite que el hilo
ejecute otras tareas. También se completa durante la cancelación cooperativa.

Pixel expone sus campos según la ABI de C de la plataforma. El adaptador
debe comprobar tamaño, alineación y desplazamientos frente al encabezado C
cuando se vincule con una estructura existente.
