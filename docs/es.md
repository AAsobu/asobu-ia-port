# Asobu IA-Port en español

[English](../README.md) · [简体中文](zh.md)

Permite que la IA de una persona use tu app, con reglas que tu app hace cumplir. Esta es la versión en Rust, la primera. También hay [una para Python](python-es.md).

Tú dices qué puede hacer la IA. El puerto añade una línea de comandos y un servidor MCP local, y se encarga de:

- **Permisos**: cada acción es libre, necesita el sí de la persona o es solo para la persona.
- **No pisar** lo que la persona cambió mientras tanto.
- **Deshacer**, campo por campo, sin tocar nada más nuevo.
- **Historial** y **lista de actividad**, para mostrarlos en tu ventana.

No tiene código de red ni programas auxiliares: la IA abre tu propio ejecutable una segunda vez. Sirve para cualquier IA que pueda ejecutar un comando o hablar MCP.

Esta guía alcanza para empezar. Casi todo el resto de la documentación está en inglés, y si algo no coincide, vale [la versión en inglés](../README.md).

## Tu app en 15 minutos

**1. Añádelo.** En Windows, Rust necesita también las herramientas de C++ de Microsoft: sin ellas, la compilación puede pararse con `link: extra operand`. Para una app nueva, ejecuta `cargo new notes` en una terminal y entra en su carpeta con `cd notes`. Después, en la carpeta de la app:

```sh
cargo add asobu-ia-port
cargo add serde --features derive
```

**2. Entrega tus datos y declara tus acciones.** Tu tipo necesita serde y `Clone`. `Saved` lo lee, lo guarda de forma segura, vuelve atrás si algo falla y hace que funcione deshacer. Esto es todo el `notes/src/main.rs`; reemplaza lo que tenga:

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

- **Tu archivo.** `notes.json` se crea con el primer cambio. Si ya existe y no se entiende, `open` falla y el archivo no se toca.
- **La carpeta del puerto.** `notes.ia-port` guarda los archivos del propio puerto, que la crea solo.
- **Usa rutas completas para los dos.** La IA puede abrir tu app desde cualquier carpeta, y con una ruta relativa vería otros datos, vacíos. En Windows, escríbelas con una `r` delante: `r"C:\Users\you\Documents\notes.json"`.
- **La guía de tu app.** `.guide(...)` es lo que la IA debería saber de tu app. En una app simple basta una frase. Para las demás, [así se escribe](app-guide-es.md).

**3. Pruébalo**, desde la carpeta `notes`:

```sh
cargo run -- ai
cargo run -- ai --name me add text="Buy milk"
cargo run -- ai list
```

Para ver un permiso, ejecuta `cargo run` en otra terminal: ese es el lado de la persona. Pide `cargo run -- ai clear`, contesta `yes` en la otra y vuelve a pedirlo.

Aparte de lo que diga cargo, cada respuesta es una línea de JSON: `{"ok":true,"data":...,"revision":...}` o `{"ok":false,"error":{"code":...,"message":...}}`. Windows PowerShell 5 quita las comillas que van dentro de un argumento. Un texto con comillas se manda por la entrada estándar, con los acentos escritos como `\u00e9`:

```powershell
'{"text": "Read \"Dune\""}' | cargo run -- ai add --json -
```

**4. Conecta una IA.** En sus ajustes de MCP, el comando es la ruta completa de tu ejecutable y el único argumento es `mcp`. Cargo lo deja en `target/debug/notes`, con `.exe` en Windows, donde hay que cerrar lo que lo esté usando antes de volver a compilar. Añade `--read-only` si esa conexión no debe poder cambiar nada nunca.

**5. Dale a la persona su lado.** Llama a `port.desk()` una vez y consérvalo mientras tu ventana esté abierta. Sin él, las acciones `ask` no se ejecutan nunca, salvo que dejes contestar [en el chat](chat.md).

- **Sin ventana**, basta la consola del ejemplo.
- **Con ventana**, muestra `desk.requests()` con un botón para `desk.accept(&r.id)` y otro para `desk.reject(&r.id)`. Aceptar no ejecuta nada: la IA tiene que volver a pedirlo. Un sí cuenta solo después de 0,8 segundos en pantalla; antes, `accept` falla con `too_soon`. Muestra entero `r.text()`, y pon entre comillas `r.reason` y los nombres, porque los elige la IA. [El lado de la persona](window.md) explica el resto.

Dos reglas evitan que tu ventana y la IA se pisen:

- **Guarda solo con `desk.change(&mut app, "add", |app| { ...; Ok(()) })`**, y haz los cambios ahí dentro.
- **Llama a `desk.reload(&mut app)?` antes de mostrar los datos.** La IA puede haberlos cambiado.

## Las cuatro clases de acción

| | Qué pasa |
|---|---|
| `read` | Se ejecuta. No puede cambiar los datos por accidente |
| `change` | Se ejecuta, se guarda y se puede deshacer |
| `ask` | No hace nada hasta que la persona acepta. Después la IA vuelve a pedirla y se ejecuta una vez. El sí vale solo para esa acción, con esos argumentos y lo que se mostró |
| `person_only` | No se ejecuta nunca. La IA solo puede decirle a la persona dónde hacerlo |

Para lo que no está en tus datos, como abrir un programa, añade `.outside_state()`: eso no se puede deshacer, así que piensa si conviene `ask`. Marca los argumentos secretos con `.secret()`.

## De qué no protege

- **De otro programa con tu mismo usuario.** Puede leer tus archivos o contestar en lugar de la persona.
- **De una IA que miente sobre su nombre.**
- **De lo que hagan y devuelvan tus propias acciones.** El puerto oculta solo lo que marques como secreto, y solo en sus archivos y en las peticiones.
- **De los valores antiguos en el disco.** Deshacer los guarda, salvo los marcados como secretos.
- **De los archivos que tu acción cree o renombre por su cuenta.** Esos no vuelven atrás.

[La lista completa](../README.md#what-it-does-not-protect-from), en inglés.

## Preguntas frecuentes

- **¿Ve mi cuenta o mi clave de API?** No. El programa de la IA abre la app en tu equipo, y el puerto no pide ninguna de las dos. Lo que la app contesta sí le llega a la empresa de esa IA.
- **¿Gasta tokens?** El puerto, no. La IA los gasta al leer las acciones y sus respuestas: conviene que sean cortas.
- **¿Qué frena a una IA que se pasa?** Solo tiene las acciones que declaras, cada una con su clase.

## Para seguir

En español: [la guía de tu app](app-guide-es.md) y [una página de tu app en el chat](panel-es.md), experimental.

En inglés: [el lado de la persona](window.md), [más sobre las acciones](actions.md), [ajustes](settings.md), [datos solo en memoria](memory.md), [un sí en el chat](chat.md), [apps que ya tienen sus propias reglas](own-rules.md) y [las IA que se probaron](assistants.md).

Licencia MIT. Es gratis y seguirá siéndolo.
