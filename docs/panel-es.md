# Una página de tu app en el chat, experimental

[English](panel.md) · [简体中文](panel-zh.md)

Algunos chats pueden mostrar una página pequeña de tu app, como una lista para marcar o un editor. [Dónde se probó](assistants.md), en inglés. Dices qué tiene, o escribes tú la página, y la biblioteca hace el resto. Es opcional: una app sin ella no cambia, y un chat que no puede mostrar páginas da los mismos datos como texto. Todavía puede cambiar en una versión posterior.

<picture><source media="(prefers-color-scheme: dark)" srcset="panel-sales-dark.png"><img src="panel-sales-light.png" width="480" alt="Un panel llamado Shop sales (ventas de la tienda). Permite elegir 7 o 30 días, y muestra tres números grandes, un gráfico con los pedidos de cada día y una tabla de productos con una barra para las existencias de cada uno. La barra de la taza es naranja y dice Low (bajo)."></picture>

El ejemplo [`sales`](../examples/sales.rs), hecho solo con partes. Los datos son inventados.

Si algo no coincide, vale [la versión en inglés](panel.md).

El código de esta página está en Rust. En Python el panel es el mismo y se escribe de otra manera: [un panel en el chat](python-es.md#un-panel-en-el-chat).

## Con partes, sin HTML

Necesita la versión 1.1 de esta biblioteca, o una posterior: `cargo add asobu-ia-port@1.1`. El panel también se declara en tu `Port`, después de las acciones y antes de `.build()`. Esto es un `src/main.rs` completo, una app Notes con menos acciones que [la de la guía](start-es.md):

```rust,no_run
use asobu_ia_port::{Arg, Fail, Panel, Part, Port, Saved, change, read, serde_json::json};
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
struct Notes {
    notes: Vec<String>,
}
type App = Saved<Notes>;

fn port() -> Result<Port<App>, Fail> {
    Port::new("notes", env!("CARGO_PKG_VERSION"), "notes.ia-port")
        .guide("Short notes, in order.")
        .action(read("list", "All the notes.").run(|app: &App, _| {
            let rows: Vec<_> = app.notes.iter().map(|text| json!({ "text": text })).collect();
            Ok(json!({ "notes": rows }))
        }))
        .action(change("add", "Adds a note.").arg(Arg::text("text").required().max(500)).run(|app: &mut App, call| {
            app.notes.push(call.text("text")?.to_owned());
            Ok(json!({}))
        }))
        .action(change("remove", "Removes the note with this text.").arg(Arg::text("text").required()).run(|app: &mut App, call| {
            let text = call.text("text")?;
            let at = app.notes.iter().position(|n| n == text);
            app.notes.remove(at.ok_or_else(|| Fail::new("no_such_note", "There is no note with that text."))?);
            Ok(json!({}))
        }))
        .panel(Panel::parts("list", [
            Part::list("notes", [Part::row([Part::text("{text}"), Part::button("remove", "Remove")])]),
            Part::field("add", "text").label("New note"),
        ]))
        .build()
}

fn main() -> Result<std::process::ExitCode, Fail> {
    let mut app = Saved::open("notes.json", Notes::default())?;
    let port = port()?;
    if let Some(code) = port.run_from_args(&mut app) {
        return Ok(code);
    }
    port.desk()?.console().run(&mut app)?;
    Ok(std::process::ExitCode::SUCCESS)
}
```

`list` es una acción `read`: cuando una IA la usa, el chat muestra el panel con lo que devolvió. `remove` y `add` son otras acciones, y `text` es un argumento de `add`. Tu `main` sigue usando `run_from_args` y no cambia.

### Verlo en el chat

Los textos del ejemplo están en inglés, y así salen en pantalla.

1. **Compílala y conéctala** como [cualquier app](start-es.md), en el paso 4 de la guía. Si ya estaba conectada, cierra lo que la esté usando antes de compilar, y después vuelve a conectarla o reinicia el programa del chat: solo pregunta qué tiene tu app cuando se conecta.
2. **Escribe en una conversación nueva:** "Muéstrame mis notas." La IA usa `list`, y el panel sale en su respuesta: tus notas, cada una con `Remove` (quitar), y un cuadro de texto para escribir otra, `New note` (nota nueva), con `Send` (enviar). Si no hay notas, dice `Nothing here.` (aquí no hay nada).
3. **Añade una nota ahí.** Tiene que aparecer en la lista.

Si solo sale texto:

- **¿La IA usó `list`?** Si no, pídesela por su nombre.
- **¿Tu app tiene el panel?** En la carpeta de tu app, `cargo run -- ai help` tiene que decir "came through the app's page" (llegó por la página de la app) en sus `rules`. Si no lo dice, falta `.panel(...)`. Si lo dice, mira si el chat abre ese mismo ejecutable, y vuelve a conectarla.
- **Si las dos cosas están bien, puede que ese chat no muestre páginas.** [Algunos no lo hacen](assistants.md), y una terminal no puede. No hay nada roto: pídelo por escrito, o usa otro chat.

### Las partes

- **Un texto con llaves muestra datos:** `"{done} of {total}"`. Con un punto, lo que hay dentro de algo: `"{owner.name}"`. En una lista, una tabla o un tablero, los nombres son los de cada fila.
- **Un control es una acción y uno de sus argumentos.** Sus límites y opciones son los del argumento, así que no los escribes dos veces. Los demás argumentos obligatorios, aquí el `text` de `remove`, salen del dato que se llama igual, o de `.with("number", 1)`.
- **Indica qué fila es con algo que no cambie en ella,** como un número propio, y nunca con su lugar en la lista. Al quitar una, los lugares cambian, y un segundo clic que ya estaba en camino sería para otra fila. En el ejemplo es el texto: dos notas con el mismo texto son la misma.
- **El panel puede usar las acciones que nombran sus partes, y ninguna más.** Un argumento marcado como secreto no puede estar en una parte.

| Para mostrar | |
|---|---|
| `Part::heading(text)`, `Part::text(text)` | Un título, una línea. `.dim()` hace una línea más tenue |
| `Part::figure(text, label)` | Un número grande |
| `Part::bar(name)` | Cuánto hay, sobre 100, `.max(50)` o `.max_from("total")`. `.low(30, "Low")` avisa por debajo de 30 |
| `Part::chart(list, x, y)` | Una línea, o `.bars()` para barras. Al tocarla dice cada valor |
| `Part::table(list)` | Con `.column(title, part)`. Los títulos la ordenan |
| `Part::list(list, parts)` | Las mismas partes para cada fila |
| `Part::board(list, column, parts)` | Tarjetas en columnas. `.option("todo", "To do")` da nombre a cada columna, y `.moves("move_card")` permite a la persona moverlas |
| `Part::row(parts)`, `Part::section(title, parts)` | Una al lado de otra, o bajo un título |

| Para cambiar algo | |
|---|---|
| `Part::button(action, label)` | También `undo` |
| `Part::check(action, argument)` | Para verdadero o falso |
| `Part::choice(action, argument)` | Para un argumento con opciones. `.option("week", "A week")` les da nombre |
| `Part::slider(action, argument)` | Para un número con `min` y `max` |
| `Part::field(action, argument)` | Para un texto. Empieza vacío: para cambiar uno que ya existe, `.value_from("name")` |

Cada uno admite `.label(text)`, y muestra el dato que se llama como su argumento, o el de `.value_from(name)`. Si un control usa la misma acción que da los datos del panel, la vuelve a leer con otro valor del argumento, como otro período: haz que esa acción devuelva también ese valor.

El aviso de lo que espera un sí, el de un clic que no llegó y `Refresh` (actualizar) vienen incluidos. Ejemplos: [`panel`](../examples/panel/main.rs), una lista de tareas; [`sales`](../examples/sales.rs), cifras, un gráfico y una tabla; y [`cards`](../examples/cards.rs), un tablero.

<picture><source media="(prefers-color-scheme: dark)" srcset="panel-cards-dark.png"><img src="panel-cards-light.png" width="600" alt="Un tablero llamado Launch (lanzamiento), con 1 de 6 tarjetas hechas y tres columnas: To do (por hacer), In progress (en curso) y Done (hecho). Cada tarjeta dice de quién es y tiene flechas. Debajo, un cuadro para una tarjeta nueva, con los botones Send (enviar) y Undo (deshacer)."></picture>

El tablero de `cards`. Las flechas mueven una tarjeta a otra columna.

**Si un nombre está mal.** Si es el de una acción o un argumento, `build` falla y dice cuál. Si es el de un dato, solo se puede ver cuando hay datos: pon `port.check_panels(&app)?` en una prueba de tu app. En el panel, esa parte dice qué falta y el resto funciona. Un `null` o una lista vacía no son un error.

**Conviene saber**

- Desde 10 000, los números se escriben con separadores. Un código, o un número escrito de otra forma, como un precio, dalo como texto.
- Un `integer` de más de 9007199254740991 no puede estar en un control: una página lo redondearía.
- Las listas largas muestran 100 filas, y más cuando se piden.
- `.words([("send", "Enviar")])` dice en otro idioma lo que el panel dice por su cuenta: `send`, `refresh`, `again`, `saving`, `reading`, `waits`, `read_only`, `empty`, `more`, `other`, `move_to`, `no_data`, `bad_data` y `revision_changed`. También, por su código, los mensajes de `no_answer`, `window_closed`, `rejected_by_person`, `stale_request` y `not_known`. Y `chat_answered`, para cuando contesta el chat en lugar de tu app: detrás va lo que dijo el chat, si dijo algo. Si no lo pones, se usa el de `no_answer`.

## Con una página propia

Para lo que las partes no hacen, escribe tú la página: HTML, con tus estilos y tu código. Lo demás es igual. Para una app con una lista de tareas y una acción `mark`:

```rust,ignore
.panel(Panel::new("list", include_str!("tasks.html")).can("mark"))
```

`can` nombra cada una de las otras acciones que la página puede usar.

```html
<ul id="list"></ul>
<p id="note"></p>
<script>
iaPort.start({
  data(d) {
    list.replaceChildren(...d.tasks.map((t) => {
      const li = document.createElement("li");
      li.textContent = t.title; // Como texto, nunca como HTML: puede escribirlo una IA.
      li.onclick = () => iaPort.call("mark", { number: t.number, done: true });
      return li;
    }));
  },
  state(s) { note.textContent = s.problem ? s.problem.message : s.busy ? "Saving…" : ""; },
});
</script>
```

Un ejemplo: [`editor`](../examples/editor/main.rs), con deslizadores, clips para arrastrar y una exportación que necesita un sí.

<picture><source media="(prefers-color-scheme: dark)" srcset="panel-editor-dark.png"><img src="panel-editor-light.png" width="520" alt="Un editor de vídeo, con un vídeo llamado A trip to the coast (un viaje a la costa). Arriba, la imagen del clip Sunrise (amanecer). Debajo, los cuatro clips en fila, deslizadores para la duración y el volumen, y los botones Move earlier (antes), Move later (después), Undo (deshacer) y Export (exportar)."></picture>

Los deslizadores cambian el clip que tiene el borde.

## Qué tiene la página

| | |
|---|---|
| `iaPort.start({data, state})` | Llámala una vez. `data` recibe lo que devolvió tu acción, al empezar y cada vez que se vuelve a leer. `state` recibe lo que está pasando |
| `iaPort.call(action, args)` | Usa una acción. Da una promesa con `{ok, data}` o `{ok: false, code, message}`. La `revision` se añade automáticamente |
| `iaPort.later(key, action, args)` | Para lo que se mueve, como un deslizador. Solo se envía el último valor de cada `key`, cuando lleva 0,3 segundos quieto |
| `iaPort.show(args)` | Vuelve a leer con otros argumentos, como otro período. Los que no nombras quedan como estaban |
| `iaPort.refresh()` | Vuelve a leer |
| `iaPort.every(seconds)` | Lee por su cuenta cada cierto tiempo, hasta que una lectura falla. `0` lo detiene. Al principio está apagado: algunos chats preguntan a la persona por cada lectura |
| `iaPort.readOnly` | Si esta conexión solo puede leer |

Lo que recibe `state`:

- `busy` y `reading`: se está haciendo algo, o leyendo.
- `waiting`: las acciones que esperan el sí de la persona, como `{action, where: "app"}`. Ella contesta en tu ventana o consola.
- `problem`: lo último que salió mal, como `{code, action, message, repeat}`, o `null` cuando otra cosa funciona o la página se vuelve a leer con `refresh`. `repeat` es una función si tiene sentido volver a intentar lo mismo. Muestra un botón para ella. Con `window_closed` también hay `where`: `"chat"` si la persona puede pedirlo en el chat, o `"closed"` si tiene que abrir tu app. Con `no_answer` también puede haber `from`: `"chat"` si fue el chat quien contestó en lugar de tu app, y entonces `says` tiene sus palabras. Vienen de fuera: muéstralas como texto.

Los nombres del tema del chat, como `--color-text-primary`, se ponen como variables de CSS si el chat los da. Al usarlos, pon tus propios colores después de la coma de `var()`, y usa `light-dark()` para los dos temas.

## Cuando un clic no llega

El programa del chat decide si un clic sigue hasta tu app, y puede pararlo sin decir por qué. La biblioteca no puede cambiar eso, y no lo intenta. Lo que hace:

- **Se nota.** `problem` dice si no contestó nadie o si contestó el chat en lugar de la app, y qué dijo el chat. Nunca asegura que no se hizo nada: la página no puede distinguir un clic que se paró de una respuesta que se perdió.
- **La página vuelve a la verdad.** Se vuelve a llamar a `data` con lo último que dijo la app, y después se lee la app otra vez. Por eso, dibuja solo a partir de `data`, y nunca como si un clic ya hubiera funcionado.
- **Volver a intentarlo es seguro.** Cada clic tiene un número. Si llegó y solo se perdió la respuesta, tu app da la misma respuesta y no hace nada dos veces. Nunca se repite solo: pulsa la persona.

Mientras sigue abierto el proceso de la conversación, se recuerdan los números de los últimos 50 clics. Más allá de eso, lo que detiene un clic viejo es la `revision`, así que no la desactives en una app con panel.

### Cuando el chat pide permiso

Algunos chats preguntan a la persona antes de que la página use una acción de tu app. Se vio en la app de escritorio de Claude, en enero de 2027:

- **En el modo manual, puede preguntar por cada cosa que hace la página, leer incluido.** Un panel lee al abrirse y después de cada cambio, así que puede haber varias preguntas por un solo clic. También puede volver a preguntar por lo mismo: en una conversación preguntó en cada cambio.
- **En modo automático no preguntó, y algunos clics no llegaron a la app.** La misma acción podía pasar una vez y la siguiente no.

Si un clic no pasa, la persona puede pedírselo a la IA por escrito o usar el modo manual. Qué permitir lo elige ella: no le digas que quite protecciones.

**Ese permiso es del chat.** Deja que el clic llegue a tu app, y nada más. No sustituye al sí de una acción `ask`, que tu app sigue pidiendo.

`destructive(false)` le dice al chat que una acción no borra ni pisa nada. Ponlo solo cuando sea verdad. No asegura que los clics pasen: con él también se pararon algunos.

## Un clic no es un sí

Lo que viene de una página sigue el mismo camino que cualquier llamada: límites, `revision`, permisos, deshacer e historial. Una acción `ask` sigue esperando a la persona en tu ventana o consola. Cuando dice que sí, la página abierta vuelve a enviar la misma llamada, una vez. Busca esa respuesta durante 10 minutos. Después, o si no puede buscarla, `problem` dice que se vuelva a pulsar cuando la persona haya contestado.

- **El historial dice `panel`** en vez de `mcp`. Sirve como información, no como prueba: depende del programa del chat.
- **La IA se entera.** `by` es el nombre del programa del chat también para un clic, así que `changes` añade `via`: `panel` a lo que llegó por una página, y `wait` lo dice si el último cambio del historial llegó así. Lo que tu app guarda por su cuenta no está en el historial, así que `wait` también dice que puede no ser lo que acaba de cambiar. Los dos dicen a la IA que probablemente fue la persona, pero que no es una prueba.
- **Límites por vía de entrada.** Con [`access`](settings.md), una página solo puede hacer lo que pueden tanto `panel` como `mcp`.
- **Varios paneles en una app.** Cada página usa solo las acciones de su propio `can`, pero es la página la que lo respeta. Lo que el puerto comprueba es que algún panel tenga la acción.
- **Un sí en el chat** nunca se pide para un clic. Sin ninguna ventana abierta, la persona puede pedir la acción en el chat. Para eso hace falta un chat que limite tu página a las acciones que se le dieron, como dice MCP Apps: uno que dejara a una página usar las acciones propias de la IA también la dejaría contestar a la pregunta con la que se pide el sí. Tu página es tuya, pero si eso te preocupa, deja [`yes_in_chat`](chat.md) apagado.

## Conviene saber también

- **Esto es para una página propia.** Las partes ya lo hacen, salvo elegir lo que [indica qué fila es](#las-partes).
- Usa nombres o números que no cambien en cada cosa, nunca su lugar en una lista.
- Cuando se quita algo, lo siguiente puede quedar bajo el segundo clic de un doble clic. No hagas caso de ese segundo clic.
- La página no puede cargar nada de internet. Pon tus estilos, tu código y tus imágenes en el archivo.
- Lo que devuelve tu acción lo ven también el chat y la IA. No devuelvas secretos, y no los pidas en una página.
- `iaPort.call` envía primero lo que `iaPort.later` aún tenía.
- Mientras la IA espera con `wait`, los clics reciben respuesta. Si llevas tú los mensajes, con `Port::mcp` o `Port::session`, `wait` contesta enseguida, sin esperar. Un clic en una acción que tarda mucho hace que `wait` también dure más.

Para seguir en español: [la primera página](es.md), [tu app en 15 minutos](start-es.md), [la guía de tu app](app-guide-es.md) y [la guía para Python](python-es.md). Las demás páginas enlazadas están en inglés.
