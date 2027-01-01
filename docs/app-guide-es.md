# La guía de tu app: la rápida

[English](app-guide.md) · [简体中文](app-guide-zh.md)

Una IA entiende lo que dice la persona, pero no conoce tu app. La guía es un texto tuyo que se la explica. `help` la devuelve junto con tus acciones.

Si tu app es simple, basta una frase, como "Notas cortas, en orden." Entonces solo importan [las cinco comprobaciones](#3-comprueba-cinco-cosas).

Si una IA que lea tus acciones todavía podría elegir mal, sigue estos pasos. [La guía detallada](app-guide-detailed.md), en inglés, tiene un ejemplo y los motivos. Si algo no coincide, vale [la versión en inglés](app-guide.md).

## 1. Rellena esta plantilla

Con MCP, la IA recibe enseguida las descripciones de tus acciones, pero la guía la tiene que pedir. Por eso, lo que haga falta para usar una acción va en su descripción. La guía es para lo que vale en toda la app o une varias acciones. Que sea corta: se lee, y se paga, en cada conversación nueva.

Quédate con las partes que ayuden y borra el resto.

```text
QUÉ ES: [una o dos frases: qué hace la persona con esta app]

PALABRAS
- [palabra de tu app]: [qué significa aquí y con qué se confunde fácilmente]

CÓMO HACER
- [una petición común, como la diría una persona]: [acción] y después [acción]

ANTES DE CAMBIAR NADA
- Lee [acción], porque [motivo].
- Solo se puede cambiar cuando [momento]. En otros momentos, [qué hacer].

EFECTOS QUE NO SE VEN A SIMPLE VISTA
- Al cambiar [esto], también [aquello]. Díselo a la persona antes de hacerlo.

SI LA PETICIÓN NO ES CLARA
- "[petición vaga]" puede ser [A] o [B]: pregunta cuál.
- Si no dicen [valor], usa [valor por defecto] y díselo.

DESDE AQUÍ NO
- [lo que esta app no puede hacer de ninguna manera]
```

Lo que solo puede hacer la persona no se escribe aquí: decláralo como una acción `person_only`.

## 2. Ponla en tu app

Es texto normal. En Rust, si es largo, puede ir en su propio archivo. La ruta parte del archivo que tiene esta línea: desde `src/main.rs`, es `guide.txt` al lado de `Cargo.toml`.

```rust,ignore
.guide(include_str!("../guide.txt"))
```

En Python, `saved` son tus datos, por ejemplo `Saved(...)`. El texto se envía como lo escribes, así que empieza sus líneas en el borde izquierdo.

```python
port = Port("editor", "1.0", saved, guide="""QUÉ ES: Edita vídeos. ...""")
```

Para ver lo que recibe una IA, ejecuta `cargo run -- ai help`, o `python notes.py ai help` con el nombre de tu archivo. Después de cambiar la guía, vuelve a compilar si es Rust y reinicia la conexión de la IA: un programa que ya está abierto sigue con el texto viejo.

## 3. Comprueba cinco cosas

- **No frena nada.** Una IA puede saltársela o entenderla mal. Lo que nunca debe pasar va en la clase de acción, en los límites de sus argumentos o en código dentro de la acción que la rechace antes de hacer nada. Si la persona tiene que estar de acuerdo antes, "díselo a la persona" no basta: que sea una acción `ask`. Si solo hace falta a veces, llama a [`need_yes`](actions.md#rules) dentro de un `change`, antes de hacer nada.
- **No es privada.** La puede leer cualquier IA que se conecte, y también cualquiera que tenga tu app. No pongas claves, datos personales ni nada que no publicarías. Lo mismo vale para las descripciones y los errores.
- **Nunca dice cómo aceptar una petición.** Tampoco declares una acción para eso. Solo acepta la persona.
- **Da un valor por defecto solo para lo que es fácil de deshacer.** Qué quitar, reemplazar o enviar, y a quién, la IA lo tiene que preguntar.
- **La escribiste tú entera, o la comprobaste.** No pongas texto que venga de los datos de la persona ni de otra gente: las IA la leen como la palabra de quien hizo la app.

## 4. Pruébala

Usa una copia de tu app con datos inventados y su propia carpeta del puerto, y apaga todo lo que envíe o abra cosas. Pide algo vago en una conversación nueva. Mira lo que hizo, no lo que dice que hizo. [Cómo probarla bien](app-guide-detailed.md#trying-it), en inglés.
