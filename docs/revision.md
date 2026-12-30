# Revisión de coherencia de Cauce

Propuestas para discutir a partir del [borrador](lenguaje.md), la
[E/S](stdio.md) y los ejemplos [lib](demo/lib.cau) y [main](demo/main.cau).
Las recomendaciones siguientes siguen pendientes de aprobación.

## 1. Una sola representación de cada resultado

El borrador ya define T ! E como abreviatura de Result<T, E>. Falta precisar
si escribir la forma larga cambia las reglas del cuerpo de la función.
Propongo que ambas formas sean intercambiables en todos los contextos.
La firma pública habitual usaría T ! E. La forma Result<T, E> resulta útil
para hablar del tipo en código genérico y reconocer sus variantes.

```ts
fn validate(n: int) -> int ! InputError {
    if n < 0 {
        fail InputError.Negative;
    }
    return n;
}

fn checked(n: int) -> int ! InputError {
    return validate(n);
}
```

Propongo que return acepte el resultado completo si coincide con el retorno
declarado. Si recibe el tipo de éxito, lo envuelve una vez. La regla se
aplica solo al Result exterior. Si ambas interpretaciones son posibles,
exigir Ok o Err explícito. La delegación directa conserva el diagnóstico
y añade el lugar de propagación. Si se necesita transformar el éxito,
se usa ? antes de operar sobre él.

```ts
let result = validate(n);
let value = result catch 0;
```

Guardar un resultado conserva el fallo hasta que se maneje. Aún hay que
especificar si guardar el resultado y luego ignorarlo produce un error.
Propuesta: diagnosticar también el abandono de un resultado local sin uso.

## 2. Separar ausencia, fallo y fin de recorrido

stdin.readLine combina dos decisiones. Su resultado tras .await tiene tipo
Option<string> ! IoError. El primer ? procesa la capa exterior. Una línea
vacía es Some(""), el fin normal es None y un fallo de lectura es Err.

```ts
let line = stdin.readLine().await?;
if let Some(text) = line {
    console.log(text)?;
}
```

Si la función envolvente devuelve Option<string> ! IoError, queda ambiguo
qué hacer con un segundo ?. Propongo que None pueda salir como Ok(None)
solo cuando el éxito declarado sea Option. En los demás casos exigir
if let o match. En generadores, usar return para terminar y fail para fallar.

## 3. Operaciones de errores que se pueden aplazar

| Necesidad | Forma suficiente para empezar |
| --- | --- |
| Recuperar un valor | catch seguido de un valor o bloque |
| Propagar | ? o fail err dentro de catch |
| Cambiar el error y conservar su origen | fail NuevoError cause err |
| Manejar varias familias | Unión en la firma y match sobre err |
| Distinguir dos etapas con el mismo error | Enum con variantes por etapa |

Dejar try y mapErr como propuestas hasta que un ejemplo real necesite
conservar un Result transformado para usarlo más tarde. Para la propagación
inmediata basta catch con fail. La traza debe viajar con el fallo al guardar
un Result, al cruzar .await y al reenviarlo. Queda por definir qué ocurre
al extraer el valor con match Err(err) y volver a emitirlo fuera de esa rama.

## 4. Una llamada, un tipo de retorno

loadProfile usa readText(path)? y la sección de tareas usa readText(path).await?.
La primera expresión requiere Result y la segunda requiere Task<Result<...>>.
Propongo readText para la versión asíncrona y readTextSync para la síncrona.
Aplicar la misma convención en archivos. Documentar por separado que las
escrituras actuales de stdout y stderr son síncronas.

| Declaración | Tipo de la llamada |
| --- | --- |
| fn f() -> T ! E | Result<T, E> |
| async fn f() -> T ! E | Task<Result<T, E>> |
| gen fn f() -> T | Iterator<T> |
| async gen fn f() -> T ! E | AsyncIterator<T, E> |

En gen, T describe cada elemento. En async gen el fallo aparece al avanzar.
Falta el caso Iterator<T, E> y su recorrido síncrono con propagación.
Probar for? item in items como equivalente de for await? para ese caso.

## 5. Tareas, permisos y cancelación

- En main.cau se espera local antes de worker. Si local empieza a fallar
  y se escribe local.await?, el error puede dejar worker sin responsable.
  Usar la espera conjunta cuando ambas tareas ya están iniciadas y deben
  terminar. La regla de comprobar cada salida sigue siendo necesaria.
- El ejemplo de cancelación del borrador descarta Completed(value), mientras
  lookup en lib.cau lo devuelve. Permitir ambas políticas mediante match.
  Exigir que el descarte deliberado se vea en el código si se decide que
  el resultado de cancelación requiere manejo obligatorio.
- Un parámetro de lectura puede devolver una referencia que luego se guarda
  en un let. Hay que decidir si conserva el permiso al cruzar una firma.
  Probar una función identidad sobre List<int> y rechazar la recuperación
  accidental de escritura. Extender la comprobación a métodos ligados.
- Una vista y un clon superficial pueden conservar referencias compartidas.
  Comprobar los elementos al transferir una colección a parallel async.
  El mecanismo concreto de transferencia sigue pendiente.

## 6. Colecciones, índices e inferencia

- Para let xs = [1, 2] propongo inferir int[] por defecto. Con un destino
  int[2] usar el tamaño fijo. En reversed([1, 2]) el parámetro T[N] aporta
  el contexto para deducir N. Para [] sin contexto exigir una anotación.
- indexOf presupone que recorrer 0..values.length demuestra que values[i]
  existe. Esa prueba caduca si otra referencia puede acortar la lista.
  Invalidarla tras .await o una llamada que pueda cambiar su longitud.
  Para un array fijo la longitud permanece estable.
- first usa values[0] como Option y el ejemplo de a[0] devuelve int.
  Probar Option para toda lectura por índice en listas dinámicas y acceso
  directo en arrays fijos con índices demostrables. Evitar que una
  optimización interna cambie el tipo visible de una expresión.
- Si una lista cambia de longitud con vistas activas, probar conservar
  el almacenamiento anterior para las vistas y separar la lista al
  redimensionarla. Documentar que desde ese momento dejan de compartir
  escrituras. Comparar con rechazar el cambio antes de aprobarlo.

## 7. Sintaxis y biblioteca

- T[] y List<T> ya son alias. Mantener ambos nombres con una sola API.
  Usar Slice<T> en operaciones que aceptan regiones sin exigir crecimiento.
- Los ejemplos usan new para constructores y Clase.new para invocarlos.
  Definir cómo se resuelve un campo oculto por un parámetro sin this.
  Probar rechazar la colisión y sugerir otro nombre local.
- Handler y Comparable usan interfaces estructurales. La verificación debe
  incluir los errores de los métodos. Un método que puede fallar con un
  error adicional rompería el contrato del llamador.
- Si los generadores y stdin.lines() ya ofrecen AsyncIterator, empezar con
  ese protocolo para secuencias. Reservar la decisión sobre Stream para
  productores con reglas de búfer y presión de lectura específicas.
- El borrador permite fallos en salida y deja defer abierto. Probar primero
  limpieza infalible o con manejo local explícito. En remote, flush()!
  puede provocar panic mientras se cancela la tarea.
- Los scripts presuponen exportación por defecto y tipos disponibles sin
  importación. Definir la lista de símbolos preimportados y la visibilidad
  de módulos antes de convertir la demo en prueba del compilador.
