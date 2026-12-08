# Registro de comandos

Usá `target/release` para las compilaciones de entrega y reutilizá ese directorio en cada actualización. Si Windows mantiene abierto un ejecutable, cerrá la instancia antes de reemplazarlo.

Registrá cada comando de terminal que uses durante el desarrollo, incluidas lecturas, inspecciones, compilaciones, pruebas, reintentos y comandos que fallen. Usá `cmdh capture` en la misma llamada que ejecuta el comando. Si `cmdh` todavía no está disponible, conservá el texto de los comandos y registralos con `cmdh record` cuando puedas ejecutar el binario.

Usá un nombre de proyecto consistente y elegí la categoría según el propósito del comando, por ejemplo Git y versiones, Compilación, Verificación, Inspección, Dependencias o Diagnóstico. Conservá el shell y el directorio reales. Para comandos multilínea o con comillas complejas, usá `--command-file` con un archivo UTF-8 o con stdin.

```powershell
cmdh capture --project 'Command Helper' --category Verificación --command 'cargo check --offline --all-targets'
```

Si una herramienta ejecuta el comando fuera de la captura, registralo con `cmdh record`, sus argumentos exactos y `--exit-code` si lo conocés. Una llamada a una API o una edición que no ejecuta un comando de shell queda fuera de este registro. Las llamadas a `cmdh` que sólo administran el catálogo son parte de la integración y se registran únicamente si forman parte de lo que estás probando.

Para convertir una entrada repetida en plantilla, conservá su `id` y usá `cmdh put`. El historial seguirá mostrando los valores efectivos de cada ejecución. Reservá `--id` en `capture` y `record` para asociar variantes del mismo comando a una entrada conocida. Pasá credenciales y otros secretos mediante variables de entorno del shell y guardá la referencia en el comando.
