![Comandos Rust Banner](./assets/banner.png)

# 🦀 Comandos Rust

**Comandos Rust** es un gestor de comandos de terminal interactivo y moderno, construido con Rust. Permite escanear, organizar, buscar y consultar todos los comandos disponibles en tu sistema de forma rápida y eficiente a través de una interfaz TUI (Terminal User Interface) elegante y fácil de usar.

## ✨ Características

- 🔍 **Escaneo Automático**: Detecta automáticamente todos los binarios disponibles en tu `$PATH`
- 📚 **Organización por Categorías**: Clasifica comandos en categorías y subcategorías
- 🔎 **Búsqueda Inteligente**: Busca comandos por nombre, descripción o tags
- 📖 **Integración con Cheat.sh**: Consulta documentación y ejemplos de uso en tiempo real
- ✏️ **CRUD Completo**: Añade, edita y elimina comandos personalizados
- 🏷️ **Sistema de Tags**: Etiqueta comandos para búsquedas más eficientes
- 💾 **Persistencia**: Guarda toda la información en formato JSON
- 🎨 **Interfaz Moderna**: TUI con colores y navegación intuitiva
- ⌨️ **Atajos de Teclado**: Navegación rápida estilo Vim

## 📋 Requisitos

- **Rust**: 1.70 o superior
- **Sistema Operativo**: Linux, macOS, o WSL en Windows
- **Dependencias opcionales**:
  - `curl`: Para consultar documentación en cheat.sh
  - `tldr`: Como alternativa a cheat.sh

## 🚀 Instalación

### Desde el código fuente

1. **Clona el repositorio**:
   ```bash
   git clone https://github.com/tu-usuario/Comandos_rust.git
   cd Comandos_rust
   ```

2. **Compila el proyecto**:
   ```bash
   cargo build --release
   ```

3. **Ejecuta la aplicación**:
   ```bash
   cargo run --release
   ```

4. **(Opcional) Instala globalmente**:
   ```bash
   cargo install --path .
   ```

### Primera ejecución

Al ejecutar por primera vez, la aplicación:
1. Mostrará una pantalla de bienvenida
2. Escaneará automáticamente todos los binarios en tu `$PATH`
3. Creará la base de datos en `~/comandos_db.json`

## ⌨️ Atajos de Teclado (Shortcuts)

### Modo Normal

| Tecla | Acción |
|-------|--------|
| `q` / `Q` | Salir de la aplicación |
| `Tab` | Cambiar entre panel de categorías y comandos |
| `↑` / `k` | Mover selección hacia arriba |
| `↓` / `j` | Mover selección hacia abajo |
| `Enter` | Ver documentación del comando (cheat.sh) |
| `a` / `A` | Añadir nuevo comando |
| `e` / `E` | Editar comando seleccionado |
| `d` / `D` | Eliminar comando seleccionado |
| `s` / `S` | Activar modo búsqueda |
| `r` / `R` | Re-escanear binarios del sistema |
| `h` / `H` / `?` | Mostrar pantalla de ayuda |

### Modo Búsqueda

| Tecla | Acción |
|-------|--------|
| `Esc` | Salir del modo búsqueda y limpiar filtro |
| `Enter` | Aplicar búsqueda y volver al modo normal |
| `Tab` | Cambiar entre búsqueda global y por categoría |
| `↑` / `↓` | Cambiar categoría (solo en modo categoría) |
| `Backspace` | Borrar último carácter |
| Cualquier letra | Añadir a la búsqueda (filtrado en vivo) |

### Modo Formulario (Añadir/Editar)

| Tecla | Acción |
|-------|--------|
| `Esc` | Cancelar y volver al modo normal |
| `Tab` | Siguiente campo |
| `Shift+Tab` | Campo anterior |
| `Enter` | Editar campo / Guardar (en botón Guardar) |
| `Backspace` | Borrar carácter en modo edición |

### Modo Cheat Sheet

| Tecla | Acción |
|-------|--------|
| `Esc` / `q` | Volver al modo normal |
| `↑` / `k` | Scroll hacia arriba |
| `↓` / `j` | Scroll hacia abajo |

### Modo Confirmación de Eliminación

| Tecla | Acción |
|-------|--------|
| `y` / `Y` | Confirmar eliminación |
| `n` / `N` / `Esc` | Cancelar eliminación |

## 📖 Uso

### Navegación Básica

1. **Explorar categorías**: Usa `Tab` para moverte al panel de categorías, luego `↑`/`↓` o `j`/`k` para navegar
2. **Ver comandos**: Selecciona una categoría para ver sus comandos en el panel derecho
3. **Consultar ayuda**: Presiona `Enter` sobre un comando para ver su documentación

### Añadir un Comando Personalizado

1. Presiona `a` en modo normal
2. Completa los campos:
   - **Comando**: Nombre del comando
   - **Descripción**: Breve descripción de su función
   - **Categoría**: Categoría principal
   - **Subcategoría**: Subcategoría (opcional)
   - **Ruta**: Ruta completa al binario
   - **Tags**: Etiquetas separadas por comas
   - **Ejemplos**: Ejemplos de uso (uno por línea)
3. Navega al botón "Guardar" con `Tab` y presiona `Enter`

### Buscar Comandos

1. Presiona `s` para activar el modo búsqueda
2. Escribe tu consulta (la búsqueda es en vivo)
3. Usa `Tab` para alternar entre búsqueda global y por categoría
4. Presiona `Enter` para aplicar o `Esc` para cancelar

### Editar un Comando

1. Selecciona el comando que deseas editar
2. Presiona `e`
3. Modifica los campos necesarios
4. Guarda los cambios con `Enter` en el botón "Guardar"

### Re-escanear Binarios

Si instalas nuevos programas, presiona `r` para volver a escanear tu `$PATH` y actualizar la base de datos.

## 📁 Estructura de Archivos

```
Comandos_rust/
├── src/
│   └── main.rs          # Código principal de la aplicación
├── assets/
│   └── banner.png       # Banner del README
├── Cargo.toml           # Configuración de dependencias
├── README.md            # Este archivo
└── ~/comandos_db.json   # Base de datos (creada en el HOME del usuario)
```

## 🗄️ Base de Datos

La base de datos se almacena en `~/comandos_db.json` con la siguiente estructura:

```json
{
  "metadata": {
    "ultimo_escaneo": "2025-11-30 08:00:00",
    "total_comandos": 1234,
    "version_sistema": "linux",
    "categorias_total": 15
  },
  "categorias": {},
  "comandos": [
    {
      "comando": "ls",
      "descripcion": "Lista archivos y directorios",
      "categoria": "Sistema",
      "subcategoria": "Archivos",
      "ruta": "/usr/bin/ls",
      "tags": ["archivos", "listar"],
      "ejemplos": ["ls -la", "ls -lh"]
    }
  ]
}
```

### Resetear la Base de Datos

Si deseas empezar de cero:

```bash
rm ~/comandos_db.json
```

La próxima vez que ejecutes la aplicación, se creará una nueva base de datos vacía y se escaneará automáticamente.

## 🛠️ Tecnologías Utilizadas

- **[Rust](https://www.rust-lang.org/)**: Lenguaje de programación
- **[Ratatui](https://ratatui.rs/)**: Framework para interfaces TUI
- **[Serde](https://serde.rs/)**: Serialización/deserialización JSON
- **[Crossterm](https://github.com/crossterm-rs/crossterm)**: Manejo de terminal multiplataforma
- **[ansi-parser](https://crates.io/crates/ansi-parser)**: Parsing de códigos ANSI

## 🤝 Contribuciones

Las contribuciones son bienvenidas! Si encuentras un bug o tienes una sugerencia:

1. Haz fork del proyecto
2. Crea una rama para tu feature (`git checkout -b feature/AmazingFeature`)
3. Commit tus cambios (`git commit -m 'Add some AmazingFeature'`)
4. Push a la rama (`git push origin feature/AmazingFeature`)
5. Abre un Pull Request

## 📝 Licencia

Este proyecto está licenciado bajo la **MIT License**.

```
MIT License

Copyright (c) 2025 Pablo

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## 📧 Contacto

**Pablo** - [GitHub](https://github.com/polblancoo)

---

<div align="center">
  <p>Hecho con ❤️ y 🦀 Rust</p>
  <p>⭐ Si te gusta este proyecto, dale una estrella en GitHub!</p>
</div>
