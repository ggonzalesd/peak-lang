# Arquitectura de Cauce

El ejecutable combina un compilador de bytecode y un runtime con máquina
virtual. La CLI decide qué fases ejecutar. Cada paquete se compila por
separado y publica su interfaz en un encabezado de C.

| Directorio | Responsabilidad | Dependencias internas |
| --- | --- | --- |
| apps/cauce | Argumentos, rutas, apertura de archivos, diagnósticos y estado de salida | compiler, bytecode, runtime |
| packages/compiler | Detección de sintaxis, módulos del prototipo, análisis de scripts, tipos y emisión | bytecode |
| packages/bytecode | Program, lectura y escritura de CAU1, verificación | Ninguna |
| packages/runtime | Ejecución, pila, variables y operaciones de entrada y salida | bytecode |

Los dos compiladores producen un Program. El formato .cb guarda la cabecera
CAU1 y las instrucciones. La CLI verifica el programa antes de guardarlo o
ejecutarlo. Quien invoque run desde C también debe verificarlo primero.

## Dónde falla un programa

- El compilador detecta nombres desconocidos, tipos incompatibles y sintaxis
  inválida. El analizador de scripts informa la línea donde detectó el error.
- El verificador recorre las instrucciones en orden y simula los tipos de la
  pila y las variables. Rechaza operandos incompletos, instrucciones desconocidas,
  lecturas sin inicialización y operaciones sin suficientes valores. Cada
  instrucción apila como máximo un valor y ocupa al menos un byte, así que
  la longitud del programa acota la profundidad de la pila.
- El runtime detecta desbordamientos y errores de los flujos al ejecutar.
  Por ejemplo, `2147483647 1 +` supera check y falla al sumar en la VM.
  Los desplazamientos empiezan en cero y excluyen la cabecera de cuatro bytes.
  CAU1 todavía carece de una tabla que relacione instrucciones con líneas.

Los paquetes devuelven los errores al llamador. El compilador y la VM usan
estado estático y recuperan el control con setjmp dentro de cada operación.
Admiten llamadas secuenciales en un proceso. Para ejecutar instancias en
paralelo habrá que pasar el estado de cada instancia explícitamente.

## Referencias de diseño

- [Lua 5.4](https://www.lua.org/source/5.4/) separa el parser, el emisor,
  la carga de bytecode y la VM en archivos de C. Cauce sigue esa división
  para distinguir errores de carga y de ejecución.
- [CPython](https://github.com/python/cpython/blob/main/InternalDocs/compiler.md)
  documenta las etapas intermedias de compilación. Cauce emite instrucciones
  directamente durante el análisis de expresiones.
- [Node.js y V8](https://nodejs.org/en/learn/getting-started/the-v8-javascript-engine)
  ilustran la separación entre el motor y la aplicación que lo integra.
  En Cauce la interpretación de los argumentos queda en apps/cauce.
- [Bun](https://github.com/oven-sh/bun/tree/main/src) agrupa el runtime
  en su propio directorio. En Cauce las operaciones de E/S aún forman parte
  de la VM y el compilador reconoce las llamadas disponibles.
