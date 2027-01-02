# Asobu IA-Port para Python, en español

[English](../python/README.md) · [简体中文](python-zh.md)

Permite que la IA de una persona use tu app de escritorio, con reglas que tu app hace cumplir.

Es para programas que una persona abre en su propio equipo: una ventana, una herramienta de terminal, un `.exe` empaquetado. **No es para páginas web ni servidores**: quien da permiso es la persona que está delante del programa.

Tú dices qué puede hacer la IA. El puerto añade una línea de comandos y un servidor MCP local, y se encarga de:

- **Permisos**: cada acción es libre, necesita el sí de la persona o es solo para la persona.
- **No pisar** lo que la persona cambió mientras tanto.
- **Deshacer**, campo por campo, sin tocar nada más nuevo.
- **Historial** y **lista de actividad**, para mostrarlos en tu ventana.

Está escrito solo en Python y no instala nada más. No tiene código de red: la IA abre tu propio programa una segunda vez. Sirve para cualquier IA que pueda ejecutar un comando o hablar MCP. Necesita Python 3.11.

Esta guía alcanza para empezar. El resto está en inglés, y si algo no coincide, vale [la versión en inglés](../python/README.md). También hay [una versión para Rust](es.md).

## Tu app en 10 minutos

**1. Instálalo.** En una terminal, en la carpeta de tu app:

```powershell
py -m venv .venv
.venv\Scripts\python -m pip install asobu-ia-port
```

En Linux y macOS es `python3 -m venv .venv` y `.venv/bin/python`.

**2. Escríbela.** Esto es una app completa, `notes.py`:

```python
"""Short notes. You use it in this console, and an assistant can use it too."""

from dataclasses import dataclass, field
from typing import Annotated

from asobu_ia_port import Arg, Port, Saved, data_folder


@dataclass
class Notes:
    notes: list[str] = field(default_factory=list)


port = Port("notes", "1.0", Saved(data_folder("notes") / "notes.json", Notes), guide="Short notes, in order.")


@port.read("list")
def all_notes(app: Notes):
    """All the notes."""
    return {"notes": app.notes}


@port.change
def add(app: Notes, text: Annotated[str, Arg(max=500)]):
    """Adds a note at the end."""
    app.notes.append(text)


@port.ask
def clear(app: Notes):
    """Removes every note."""
    app.notes.clear()


port.person_only("print", "Prints the notes. In the File menu.")

if __name__ == "__main__":
    port.run(show=lambda app: app.notes)
```

- **Tus datos** son una dataclass, o un `dict` o una `list` de JSON simple. Di qué hay dentro, como en `list[str]` o `list[Task]`. `Saved` los guarda en un archivo JSON, que se crea con el primer cambio. Si el archivo existe y no se entiende, todo falla con `bad_file` y el archivo no se toca.
- **`data_folder("notes")`** es una carpeta de la persona para esta app: `C:\Users\you\.notes` en Windows. Usa esa u otra ruta completa, porque la IA puede abrir tu app desde cualquier carpeta. **En Windows, no guardes datos en `AppData`**: a los programas de algunas IA, Windows les da otra, y la persona y la IA verían datos distintos. El puerto guarda sus propios archivos junto al tuyo, en `notes.ia-port`.
- **Cada acción** es una función normal. La IA lee su docstring, y las anotaciones dicen qué puede mandar.
- **`guide`** es lo que la IA debería saber de toda la app. En una app simple basta una frase. Para las demás, [así se escribe](app-guide-es.md).

**3. Pruébala.**

```powershell
.venv\Scripts\python notes.py ai add text="Buy milk"
.venv\Scripts\python notes.py ai list
```

Para ver un permiso, ejecuta `.venv\Scripts\python notes.py` en otra terminal: ese es el lado de la persona. Pide `ai clear`, contesta `yes` en la otra y vuelve a pedirlo.

Cada respuesta es una línea de JSON: `{"ok": true, "data": ..., "revision": ...}` o `{"ok": false, "error": {"code": ..., "message": ...}}`. Con `ai help`, la IA tiene todo lo que necesita. Windows PowerShell 5 quita las comillas que van dentro de un argumento, así que un texto con comillas se manda de esta manera:

```powershell
'{"text": "Read \"Dune\""}' | .venv\Scripts\python notes.py ai add --json -
```

**4. Conecta una IA.** En sus ajustes de MCP van un comando y sus argumentos. Usa rutas completas y el Python de tu entorno virtual: así no hay que activar nada.

```json
{
  "command": "C:\\path\\to\\your\\app\\.venv\\Scripts\\python.exe",
  "args": ["C:\\path\\to\\your\\app\\notes.py", "mcp"]
}
```

Añade `"--read-only"` al final si esa conexión no debe poder cambiar nada nunca.

## Las cuatro clases de acción

| | Qué pasa |
|---|---|
| `@port.read` | Se ejecuta. Recibe una copia, así que no puede cambiar tus datos por accidente |
| `@port.change` | Se ejecuta, se guarda y se puede deshacer |
| `@port.ask` | No hace nada hasta que la persona acepta. Después la IA vuelve a pedirla y se ejecuta una vez. El sí vale solo para esa acción, con esos argumentos y lo que se mostró |
| `port.person_only(name, help)` | No se ejecuta nunca. La IA solo puede avisar a la persona, así que di en qué parte de tu app está |

Una acción recibe primero tus datos. Cámbialos ahí, y devuelve lo que la IA deba saber, o nada. El puerto añade `help`, `status`, `requests`, `changes`, `undo` y `wait`.

- **Para negarte**, `raise Fail("no_such_note", "There is no note 7.")`. La IA ve las dos cosas, y no se guarda nada.
- **Para decir exactamente qué se pregunta**, da una función: `@port.ask(request=lambda app: Show(f"Remove {len(app.notes)} notes", app.notes))`. No pongas secretos ahí.
- **Para preguntar solo a veces**, añade un parámetro `call: Call` a un `change` y usa `call.need_yes("Remove 12 notes")` cuando haga falta, antes de hacer nada y de abrir ningún hilo. Si una parte se puede hacer sin el sí, `call.request(...)` no detiene tu código: haz lo que necesita el sí solo si da `"accepted"`, y si da `"pending"`, di en tu respuesta qué falta. `call.reason` es para qué lo quiere la IA, con sus palabras.
- **Para lo que no está en tus datos**, como enviar algo o abrir un programa, usa `outside=True`. Eso no se puede deshacer, así que piensa si conviene `ask`.
- **Secretos**: marca el argumento, `Arg(secret=True)`, y el campo que lo guarda, `Port(..., secrets=["token"])`. Marca los dos. En tu propio archivo sigue estando.

## El lado de la persona

**En una terminal** basta `port.run()`. `show` dice qué mostrar de tus datos.

**Con ventana**, da una función: `port.run(window)`. Recibe el `desk`, y el programa termina cuando ella termina. [`examples/window.py`](../python/examples/window.py) es esta misma app con tkinter. No hacen falta hilos: mira unas cuantas veces por segundo.

```python
def tick():
    root.after(200, tick)
    if desk.changed():
        draw(desk.read())          # la IA puede haberlo cambiado
    for r in desk.requests():      # solo mientras se puedan ver
        ...                        # r.text entero, y después los botones:
                                   # desk.accept(r.id), desk.reject(r.id), desk.block(r.action)
```

- **Guarda solo así**, y haz los cambios ahí dentro. Primero vuelve a leer tus datos, así que tú y la IA no se pisan:

  ```python
  with desk.change("add") as app:
      app.notes.append(text)
  ```

- **Aceptar no ejecuta nada**: la IA tiene que volver a pedirlo. Las peticiones y los permisos terminan al cerrar la ventana.
- Un sí cuenta solo después de 0,8 segundos en pantalla, para que un segundo clic no acepte algo sin leer.
- `r.reason` y `r.asked_by` son palabras de la IA. Muéstralas entre comillas.
- `desk.connections()` dice quién está conectado por MCP, y `desk.activity()`, las últimas 20 llamadas. Nadie comprobó esos nombres.
- `desk.undo()`, `desk.changes()` y `desk.history()` también son para la persona.

## Un panel en el chat

Algunos chats pueden mostrar una página pequeña de tu app, para marcar o mover cosas en ella. Es experimental, y puede cambiar en una versión posterior.

Los paneles llegaron en la versión X.Y.Z. Si la tuya es anterior, cierra lo que esté usando tu app y ejecuta `.venv\Scripts\python -m pip install -U asobu-ia-port`.

En la app de arriba, añade `Part` a lo que importas, cambia la acción `list` por esta y pon el panel después de todas las acciones, antes de `if __name__`:

```python
@port.read("list")
def all_notes(app: Notes):
    """All the notes."""
    return {"notes": [{"text": text} for text in app.notes]}

port.panel("list", [
    Part.list("notes", Part.text("{text}")),
    Part.field("add", "text", label="New note"),
])
```

Cuando la IA usa `list`, el chat muestra las notas y un cuadro para añadir otra. El chat pregunta qué tiene tu app solo al conectarse: después de cambiar el panel, vuelve a conectarla. Un chat que no puede mostrar páginas da los mismos datos como texto.

**Para ver que funciona**, pide en una conversación nueva: "Muéstrame mis notas." Si solo sale texto, `.venv\Scripts\python notes.py ai help` tiene que decir "came through the app's page" (llegó por la página de la app) en sus `rules`. Si no lo dice, falta el panel o la versión es anterior. Si lo dice, falta mirar el chat: [qué comprobar](panel-es.md#verlo-en-el-chat).

- **Un texto con llaves muestra datos**, `"{done} of {total}"`. En una lista, una tabla o un tablero, los nombres son los de cada fila, así que cada fila es un `dict` o una dataclass.
- **Un control es una acción y uno de sus argumentos**, con los límites y las opciones que ya tiene. Los demás argumentos obligatorios salen de los datos con el mismo nombre, o de `fixed={"done": True}`. Di qué fila es con algo que no cambie, como un número propio, nunca con su lugar en la lista.
- **El chat puede pedir permiso** por cada cosa que hace el panel, leer incluido, o parar un clic. Ese permiso es del chat: no es el sí de una acción `ask`. [Qué puede hacer la persona](panel-es.md#cuando-el-chat-pide-permiso).
- **Un clic nunca es un sí.** Una acción `ask` sigue esperando a la persona en tu ventana o consola. Un clic no puede hacer más que la IA de esa conversación, y solo lo que el panel nombra.

| Para mostrar | Para cambiar algo |
|---|---|
| `Part.heading(text)`, `Part.text(text, dim=True)` | `Part.button(action, label)`, también `undo` |
| `Part.figure(text, label)` | `Part.check(action, argument)` |
| `Part.bar(name, max="total", low=(30, "Low"))` | `Part.choice(action, argument, options={"week": "A week"})` |
| `Part.chart(rows, x, y, bars=True)` | `Part.slider(action, argument)`, con `min` y `max` |
| `Part.table(rows, {"Product": part})`, `Part.list(rows, *parts)` | `Part.field(action, argument)`. Para cambiar un texto que ya está, `value="name"` |
| `Part.board(rows, column, *parts, options=...)` | El mismo, con `moves="move_card"` |
| `Part.row(*parts)`, `Part.section(title, *parts)` | |

Si el nombre de una acción está mal, el programa no arranca y dice cuál es. Si está mal uno de los datos, solo se ve cuando hay datos: llama a `port.check_panels()` en una prueba de tu app. `words={"send": "Enviar"}` dice en otro idioma lo que el panel dice por su cuenta.

Para lo que no hacen las partes, escribe tú la página: `port.panel("list", html=page, can=["add"])`. Lo que va dentro es igual en todos los lenguajes: [una página propia](panel-es.md#con-una-página-propia).

Ejemplos: [`panel.py`](../python/examples/panel.py), una lista para marcar, y [`cards.py`](../python/examples/cards.py), un tablero.

## De qué no protege

- **De otro programa con tu mismo usuario.** Puede leer y cambiar tus archivos, o contestar en lugar de la persona. Una IA que puede ejecutar cualquier comando es uno de ellos.
- **De una IA que miente sobre su nombre.**
- **De lo que hagan y devuelvan tus propias acciones.** Una acción que devuelve un secreto lo entrega.
- **De los valores antiguos en el disco.** Deshacer los guarda, salvo los marcados como secretos.

## Para seguir

En español: [la guía de tu app](app-guide-es.md) y [una página de tu app en el chat](panel-es.md), con los ejemplos en Rust.

En inglés, en [la guía de Python](../python/README.md): un sí en el chat, límites para cada IA, otras palabras, datos que están solo en tu ventana, empaquetar con PyInstaller y [lo que todavía no tiene](../python/README.md#what-it-does-not-have-yet).

Licencia MIT. Es gratis y seguirá siéndolo.
