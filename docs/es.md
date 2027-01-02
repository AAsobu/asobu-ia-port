<h1><picture><source media="(prefers-color-scheme: dark)" srcset="img/banner-dark.png"><img src="img/banner-light.png" alt="Asobu IA-Port. Las IA usan tu app. Tu app pone las reglas. Un dibujo de una clavija y una toma con cuatro agujeros: read y change están abiertos, ask tiene una tapa y person only está cerrado."></picture></h1>

[English](../README.md) · [简体中文](zh.md)

Una biblioteca para que la IA de una persona use tu app, con reglas que tu app hace cumplir. Gratis, con licencia MIT, para Windows, Linux y macOS.

**Rust:** [crates.io](https://crates.io/crates/asobu-ia-port), [guía](start-es.md), [API](https://docs.rs/asobu-ia-port)<br>
**Python:** [PyPI](https://pypi.org/project/asobu-ia-port/), [guía](python-es.md)

Las imágenes tienen el texto en inglés. También están en inglés la API y las páginas marcadas así. Si algo no coincide, vale [la versión en inglés](../README.md).

## Pregunta antes de lo importante

<picture><source media="(prefers-color-scheme: dark)" srcset="img/demo-dark.webp"><img src="img/demo-light.webp" alt="Un dibujo: una IA añade una nota a una app por su cuenta. Para quitar todas las notas, tiene que esperar a que la persona acepte en la app."></picture>

Tú dices qué puede hacer la IA, y cada acción es de una de estas cuatro clases:

| | Qué pasa |
|---|---|
| `read` | Se ejecuta. Tu código no puede cambiar los datos por accidente |
| `change` | Se ejecuta, se guarda y se puede deshacer |
| `ask` | No hace nada hasta que la persona acepta. Después la IA vuelve a pedirla y se ejecuta una vez, y solo eso |
| `person_only` | No se ejecuta nunca. A la IA se le dice que avise a la persona |

## La persona y la IA pueden trabajar a la vez

<picture><source media="(prefers-color-scheme: dark)" srcset="img/demo-editor-dark.webp"><img src="img/demo-editor-light.webp" alt="Un dibujo: en un editor de vídeo, una IA hace un tráiler en muchos pasos a partir de una sola petición. Mientras tanto, la persona cambia el título, así que el paso siguiente se rechaza hasta que la IA vuelve a leer el proyecto, y el título nuevo se queda. Para exportar el vídeo, espera a que la persona acepte."></picture>

Si la persona cambió algo mientras tanto, la IA tiene que volver a mirar antes de seguir. Se comprueba cuando la IA dice qué versión vio, como le pide `help`; [un ajuste](settings.md) (en inglés) puede hacerlo obligatorio.

## Tu app, dentro del chat

<picture><source media="(prefers-color-scheme: dark)" srcset="img/panels-dark.webp"><img src="img/panels-light.webp" alt="Tres paneles reales en un chat. En las ventas de una tienda, la persona elige 30 días y el gráfico cambia. En un tablero, pasa una tarjeta a Done y la IA añade otra. En un editor de vídeo, arrastra un clip a otro lugar y sube el volumen."></picture>

Di qué tiene el panel, como una lista, una tabla, un gráfico o un tablero, y la biblioteca hace la página. Es experimental, y no todos los chats muestran paneles: en esos, la IA recibe los mismos datos como texto. [Cómo hacer uno](panel-es.md).

## De qué se encarga

<p>
<a href="window.md"><picture><source media="(prefers-color-scheme: dark)" srcset="img/card-ask-dark.png"><img width="270" src="img/card-ask-light.png" alt="El sí de la persona. Espera a que acepte, y entonces se ejecuta una vez."></picture></a>
<a href="actions.md"><picture><source media="(prefers-color-scheme: dark)" srcset="img/card-undo-dark.png"><img width="270" src="img/card-undo-light.png" alt="Deshacer, campo por campo. Solo vuelve atrás lo que cambió la IA. Lo más nuevo se queda."></picture></a>
<a href="settings.md"><picture><source media="(prefers-color-scheme: dark)" srcset="img/card-keep-dark.png"><img width="270" src="img/card-keep-light.png" alt="Sin pisarse. Si algo cambió mientras tanto, primero tiene que volver a mirar."></picture></a>
<a href="panel-es.md"><picture><source media="(prefers-color-scheme: dark)" srcset="img/card-panel-dark.png"><img width="270" src="img/card-panel-light.png" alt="Paneles en el chat. Una página pequeña de tu app. Experimental."></picture></a>
<a href="window.md"><picture><source media="(prefers-color-scheme: dark)" srcset="img/card-history-dark.png"><img width="270" src="img/card-history-light.png" alt="Historial y actividad. Quién hizo qué y cuándo, listo para tu ventana."></picture></a>
<a href="app-guide-es.md"><picture><source media="(prefers-color-scheme: dark)" srcset="img/card-guide-dark.png"><img width="270" src="img/card-guide-light.png" alt="Una guía de tu app. Lo que una IA debería saber para usarla bien."></picture></a>
</p>

De estas tarjetas, solo las de los paneles y la guía llevan a páginas en español.

También [un sí en el chat](chat.md), [límites para cada IA](settings.md) y [apps con datos solo en memoria](memory.md) (en inglés).

## Cómo funciona

<picture><source media="(prefers-color-scheme: dark)" srcset="img/how-dark.png"><img src="img/how-light.png" alt="Un dibujo: la IA abre tu app una segunda vez, y el puerto que lleva dentro comprueba cada llamada antes de que llegue a tus datos. Tu ventana, abierta al mismo tiempo, es donde la persona dice que sí. No hay que alojar nada ni crear una cuenta."></picture>

La biblioteca añade a tu app una línea de comandos y un servidor MCP local. No tiene código de red ni programas auxiliares: la IA abre tu propio ejecutable. Sirve para cualquier IA que pueda ejecutar un comando o hablar MCP. Si tu app ya guarda, comprueba y deshace por su cuenta, [esto](own-rules.md) dice qué apagar (en inglés).

## Empezar

```sh
cargo add asobu-ia-port
cargo add serde --features derive
```

Para Python, ejecuta `python -m pip install asobu-ia-port` y sigue [su guía](python-es.md). Esto es una app entera en Rust, con una acción de cada clase:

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

Pruébala en una terminal:

```sh
cargo run -- ai add text="Buy milk"
cargo run -- ai list
```

Antes de conectar una IA, escribe rutas completas para `notes.json` y `notes.ia-port`, y en Windows que no estén en `AppData`: si no, puede ver datos distintos de los de la persona. Sus ajustes de MCP necesitan la ruta completa de tu programa y un solo argumento, `mcp`. **[Tu app en 15 minutos](start-es.md)** va paso a paso: los archivos, la ventana donde la persona dice que sí y cómo escribir acciones.

## De qué no protege

- **De otro programa con el mismo usuario.** Puede leer tus archivos o contestar en lugar de la persona.
- **De una IA que miente sobre su nombre.** `access` sirve para tener orden; no es seguridad.
- **De lo que hagan y devuelvan tus propias acciones.** El puerto oculta solo lo que marques como secreto, y solo en sus propios archivos y en las peticiones. Tu archivo de datos lo sigue teniendo, y una acción que lo devuelve lo revela. Marca tanto el argumento como el campo que lo guarda.
- **De los valores antiguos en el disco.** Deshacer los guarda, salvo los marcados como secretos. Con `Memory` no los guarda.
- **De los archivos que tu acción cree o renombre por su cuenta.** Esos no vuelven atrás.
- **De dos versiones de tu app con el mismo archivo.** La antigua quita los campos que no conoce. Con `#[serde(deny_unknown_fields)]` en tu tipo, se niega a abrirlo.

## Preguntas frecuentes

- **¿Ve mi cuenta o mi clave de API?** No. El programa de la IA abre la app en tu equipo, y el puerto no pide ninguna de las dos. Lo que la app contesta sí le llega a la empresa de esa IA.
- **¿Gasta tokens?** El puerto, no. La IA los gasta al leer las acciones y sus respuestas, así que conviene que sean cortas.
- **¿Qué frena a una IA que se pasa?** Solo tiene las acciones que declaras, cada una de [su clase](#pregunta-antes-de-lo-importante). Lee también [de qué no protege el puerto](#de-qué-no-protege).

## Más

- **Para hacer tu app:** [la guía de tu app](app-guide-es.md). En inglés: [el lado de la persona](window.md), [más sobre las acciones](actions.md) y [ajustes](settings.md).
- **Las IA:** [cuáles se probaron y cómo se comporta cada una](assistants.md) (en inglés).
- **Esta biblioteca:** [cómo está organizado el código](code.md) y [cómo escribir el puerto en otro lenguaje](other-languages/README.md) (en inglés).

## Estado

En Rust, desde la versión 1.0 y hasta una 2.0, los nombres y los códigos conservan su significado. La de Python es más nueva: mientras sea 0.x, los nombres pueden cambiar, y [le faltan algunas cosas](../python/README.md#what-it-does-not-have-yet) (en inglés). Las versiones siguientes pueden añadir más y cambiar la redacción de los mensajes. El panel es experimental. Necesita Rust 1.89, o Python 3.11. Revisión de MCP 2026-07-28, y clientes desde 2024-11-05 hasta 2025-11-25; solo herramientas y la página de un panel: no hay otros recursos, ni prompts, progreso o suscripciones. Un programa sin consola en Windows también funciona. Hecho para Windows, Linux y macOS. Las pruebas automáticas pasan en los tres. Solo en Windows se probó además a mano, con una consola real, una ventana gráfica y [tres IA](assistants.md) (en inglés); la de Python, con una de ellas.

## Licencia y apoyo

MIT. Mira [LICENSE](../LICENSE). Es gratis y seguirá siéndolo. Si te resulta útil, puedes [invitarme a un café](https://ko-fi.com/aasobu).
