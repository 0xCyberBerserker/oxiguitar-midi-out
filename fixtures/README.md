# Two strings and a kit

## English

`two-strings-and-kit.gp5` is an original two-bar integration score in 4/4 at 90 BPM. Playback lasts 5⅓ seconds. The score is dedicated to the public domain under CC0 1.0.

| Time from Play | Guitar | Drums (MIDI channel 10) |
| --- | --- | --- |
| 0 s | String 1 plays D4 (62) with a bend from 0 to +200 cents by ⅔ s. String 2 holds B3 (59) at its original pitch. Both end at 1⅓ s. | Kick (36), then closed hi-hat (42) at ⅔ s |
| 1⅓ s | Palm-muted F♯1 (30) on string 7, then G♯1 (32) at 2 s | Snare (38), then hi-hat (42) at 2 s |
| 2⅔ s | A3 (57) on string 2, hammer-on to B3 (59) at 3⅓ s | Kick (36), then snare (38) at 3⅓ s |
| 4 s | F♯1 (30) on string 7, sustained to the end | Hi-hat (42), then snare (38) at 4⅔ s |

Pause during the first chord to check that both notes stop. Loop bar 1 to check that each pass starts with a fresh pitch bend. Read the timeline with `oxiguitar-cli events fixtures/two-strings-and-kit.gp5`. To regenerate the same file with PyGuitarPro 0.11, run `python3 fixtures/generate.py` from the repository root. The plugin and the score work without Python.

### Checking a live ALSA capture

Pick the direct or bridge source shown by `aseqdump -l`. Before pressing Play, start this command in a terminal and replace `client:port` with its address.

```bash
LC_ALL=C stdbuf -oL aseqdump -R -p client:port | python3 fixtures/check_capture.py stamp > full.log
```

Play the complete fixture at 100%, then end the capture and run `python3 fixtures/check_capture.py full full.log`. For the stop test, capture to a second file, loop just bar 1 and stop 0.3–0.9 seconds into the second pass, during the held chord. Run `python3 fixtures/check_capture.py loop-stop loop.log`. With the METAL-GTX map installed, append `--metal-gtx` to the verification command to check each guitar note's keyswitch as well. A MIDI capture measures the events that actually reach ALSA.

## Español

`two-strings-and-kit.gp5` es un estudio original de dos compases en 4/4 a 90 BPM. Dura 5⅓ segundos. La partitura se dedica al dominio público bajo CC0 1.0.

| Tiempo desde Play | Guitarra | Batería (canal MIDI 10) |
| --- | --- | --- |
| 0 s | La cuerda 1 toca Re4 (62), con un bend que alcanza +200 cents a los ⅔ s. La cuerda 2 sostiene Si3 (59) en su afinación inicial. Ambas terminan a los 1⅓ s. | Bombo (36) y, a los ⅔ s, charles cerrado (42) |
| 1⅓ s | Fa♯1 (30) con palm mute en la cuerda 7, seguido de Sol♯1 (32) a los 2 s | Caja (38) y, a los 2 s, charles (42) |
| 2⅔ s | La3 (57) en la cuerda 2, ligado ascendente a Si3 (59) a los 3⅓ s | Bombo (36) y, a los 3⅓ s, caja (38) |
| 4 s | Fa♯1 (30) en la cuerda 7 hasta el final | Charles (42) y, a los 4⅔ s, caja (38) |

Pausa durante el primer acorde para comprobar que cesan ambas notas. Repite el primer compás en bucle y comprueba que el bend vuelve a empezar desde cero. Consulta los eventos con `oxiguitar-cli events fixtures/two-strings-and-kit.gp5`. Para regenerar el mismo archivo con PyGuitarPro 0.11, ejecuta `python3 fixtures/generate.py` desde la raíz del repositorio. La reproducción de la partitura es independiente de Python.


### Comprobar una captura ALSA en directo

Elige la salida directa o el puerto del puente que muestra `aseqdump -l`. Antes de pulsar Play, ejecuta el comando del ejemplo anterior y sustituye `client:port` por su dirección. Reproduce la partitura entera al 100 %, finaliza la captura y ejecuta `python3 fixtures/check_capture.py full full.log`.

Para la parada, captura en `loop.log`, repite solo el primer compás y detén la reproducción entre 0,3 y 0,9 segundos después del inicio de la segunda vuelta, mientras suena el acorde. Ejecuta `python3 fixtures/check_capture.py loop-stop loop.log`. Con el mapa METAL-GTX instalado, añade `--metal-gtx` a la orden de verificación para comprobar también el keyswitch que precede a cada nota de guitarra. La captura mide los eventos recibidos por ALSA.
