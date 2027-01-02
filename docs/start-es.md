# Tu app en 15 minutos

[English](start.md) · [简体中文](start-zh.md)

Para Rust. Aquí está todo lo que necesita una app simple. [La página principal](es.md) dice qué hace la biblioteca. Si algo no coincide, vale [la versión en inglés](start.md).

**1. Añádelo.** En Windows, Rust necesita también las herramientas de C++ de Microsoft: sin ellas, la compilación puede pararse con `link: extra operand`. Para una app nueva, ejecuta `cargo new notes` en una terminal y entra en su carpeta con `cd notes`. Después, en la carpeta de la app:

```sh
cargo add asobu-ia-port
cargo add serde --features derive
```

**2. Entrega tus datos y declara tus acciones.** Tu tipo necesita serde y `Clone`. `Saved` lo lee, lo guarda de forma segura, vuelve atrás si algo falla y hace que funcionen deshacer y las revisiones. `.guide(...)` es lo que una IA debería saber: en una app simple basta una frase, y [esto](app-guide-es.md) ayuda con el resto. Esto es todo el `notes/src/main.rs`; reemplaza lo que tenga:

```rust,no_run
use asobu_ia_port::{Arg, Fail, Port, Saved, ask, change, person_only, read, serde_json::json};
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
struct Notes {
    notes: Vec<String>,
}
type App = Saved<Notes>;

fn port() -> Result<Port<App>, Fail> {
    Port::new("notes", env!("CARGO_PKG_VERSION"), "notes.ia-port")
        .guide("Short notes, in order.")
        .action(read("list", "All the notes.").run(|app: &App, _| Ok(json!({ "notes": app.notes }))))
        .action(change("add", "Adds a note.").arg(Arg::text("text").required().max(500)).run(|app: &mut App, call| {
            app.notes.push(call.text("text")?.to_owned());
            Ok(json!({}))
        }))
        .action(ask("clear", "Removes every note.").run(|app: &mut App, _| {
            app.notes.clear();
            Ok(json!({}))
        }))
        .action(person_only("print", "Prints the notes. In the File menu."))
        .build()
}

fn main() -> Result<std::process::ExitCode, Fail> {
    let mut app = Saved::open("notes.json", Notes::default())?;
    let port = port()?;
    // Abierta por una IA: `notes ai ...` o `notes mcp`.
    if let Some(code) = port.run_from_args(&mut app) {
        return Ok(code);
    }
    // Abierta por la persona: aquí va tu ventana. Sin ventana, basta con esto.
    port.desk()?.console().run(&mut app)?;
    Ok(std::process::ExitCode::SUCCESS)
}
```

- **Tu archivo.** `notes.json` se crea con el primer cambio, como JSON con sangría. Si existe y no se entiende, `open` falla y el archivo no se toca.
- **La carpeta del puerto.** `notes.ia-port` tiene los archivos del propio puerto. El puerto la crea, junto con las carpetas que falten por encima.
- **Usa rutas completas para los dos.** Una IA puede abrir tu app desde cualquier carpeta, y una ruta relativa le daría otros datos, vacíos. En Windows, escríbelas con una `r` delante: `r"C:\Users\you\Documents\notes.json"`. **En Windows, no guardes datos en `AppData`**: a los programas de algunas IA, Windows les da otra carpeta `AppData`, así que la persona y la IA verían datos distintos, y las peticiones no le llegarían nunca a la persona.

**3. Pruébalo**, desde la carpeta `notes`:

```sh
cargo run -- ai
cargo run -- ai --name me add text="Buy milk"
cargo run -- ai list
```

Para ver un permiso, ejecuta `cargo run` en otra terminal: ese es el lado de la persona. Pide `cargo run -- ai clear`, contesta `yes` en la otra y vuelve a pedirlo.

`--text "Buy milk"` también funciona. Aparte de lo que diga cargo, cada respuesta es una línea de JSON: `{"ok":true,"data":...,"revision":...}` o `{"ok":false,"error":{"code":...,"message":...}}`. Si tu app falla antes de `run_from_args`, solo sale lo que escriba tu app. `help` les cuenta a las IA todo esto y lo que sigue. Windows PowerShell 5 quita las comillas que van dentro de un argumento, así que un texto con comillas va por la entrada estándar, con los acentos escritos como `\u00e9`:

```powershell
'{"text": "Read \"Dune\""}' | cargo run -- ai add --json -
```

**4. Conecta una IA.** En sus ajustes de MCP, el comando es la ruta completa de tu ejecutable y el único argumento es `mcp`. Cargo lo deja en `target/debug/notes`, con `.exe` en Windows, donde hay que cerrar lo que lo esté usando antes de volver a compilar. La app de escritorio de GitHub Copilot no carga el `.mcp.json` de una carpeta hasta que confías en esa carpeta. Añade `--read-only` para una conexión que no pueda cambiar nada nunca. Si tu app ya usa `ai` o `mcp` para otra cosa, mira `start_words` en [los ajustes](settings.md) (en inglés).

**5. Dale a la persona su lado.** Llama a `port.desk()` una vez y consérvalo mientras tu ventana esté abierta. Tiene que estar abierto cuando la IA pide y cuando vuelve a pedir: no sirve un programa que lo abre, contesta y se cierra, porque las peticiones y el sí se acaban con él, y la IA recibe `window_closed`. Sin `port.desk()`, las acciones `ask` no se pueden ejecutar nunca, salvo que dejes que la persona [conteste en el chat](chat.md) (en inglés). Eso es más débil: no protege del programa que muestra el chat.

- **Sin ventana**, basta la consola de Notes. [`examples/todo.rs`](../examples/todo.rs) también muestra sus datos y tiene sus propios comandos: en una copia de este repositorio, `cargo run --example todo`.
- **Con ventana:** muestra `desk.requests()`, pidiéndolo solo cuando lo dibujas, con un botón para `desk.accept(&r.id)` y otro para `desk.reject(&r.id)`. Aceptar no ejecuta nada: la IA tiene que volver a pedirlo. Muestra entero `r.text()` con los botones debajo, y pon entre comillas `r.reason` y los nombres, porque los elige la IA. Un sí cuenta solo después de 0,8 segundos en pantalla, para que un segundo clic no acepte algo sin leer. [El lado de la persona](window.md) tiene el resto (en inglés).

Dos reglas evitan que tu ventana y una IA se pisen:

- **Guarda solo con `desk.change(&mut app, "add", |app| { ...; Ok(()) })`**, y haz los cambios ahí dentro: lo que `app` tuviera sin guardar se pierde.
- **Llama a `desk.reload(&mut app)?` antes de mostrar los datos.** Una IA puede haberlos cambiado.

## Las cuatro clases de acción

| | Qué pasa |
|---|---|
| `read` | Se ejecuta. Tu código no puede cambiar los datos por accidente |
| `change` | Se ejecuta, se guarda y se puede deshacer |
| `ask` | No hace nada hasta que la persona acepta. Después la IA vuelve a pedirla y se ejecuta una vez. El sí vale solo para esa acción, esos argumentos y lo que se mostró |
| `person_only` | No se ejecuta nunca, así que no lleva argumentos. A la IA se le dice que avise a la persona: di en la descripción de la acción dónde está y qué hay que elegir |

Lo que verá la persona se puede precisar con [`.request(...)`](actions.md#asking) (en inglés). No pongas secretos en su texto ni en sus detalles: se muestran y se guardan en un archivo. Marca los argumentos secretos con `.secret()`. Para lo que no está en tus datos, como abrir un programa, añade `.outside_state()`: eso no se puede deshacer, así que piensa si conviene `ask`. El puerto añade `help`, `status`, `requests`, `changes`, `undo` y `wait`.

## Escribir acciones

| Argumento | En tu código |
|---|---|
| `Arg::text("a")`, `Arg::choice("a", &["x", "y"])` | `call.text("a")?` da `&str` |
| `Arg::integer("a")`, `Arg::number("a")` | `call.integer("a")?` da `i64`, y `call.number("a")?` da `f64` |
| `Arg::flag("a")`, `Arg::texts("a")` | `call.flag("a")` y `call.texts("a")`: falso y vacío si no se enviaron |

- Añade `.required()`, `.secret()`, `.help("...")`, `.min(1)` y `.max(200)`. El mínimo y el máximo también son valores válidos. Si el argumento no es un número, cuentan letras o elementos. Se escriben como enteros de hasta 32 bits, o como `f64`.
- Para un argumento opcional, `call.get("a")` da `None` cuando falta. `text`, `integer` y `number` fallan con `missing_argument`.
- Para negarte, devuelve `Err(Fail::new("no_such_note", "There is no note 7."))`. La IA ve las dos cosas; el código lo eliges tú. No se guarda nada.

Antes de darle tu app a nadie, lee [de qué no protege el puerto](es.md#de-qué-no-protege).
