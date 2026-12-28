import type { ExportField, ExportOptions } from '@kition/base/editor'

/** The words the fields take from the kit's strings. */
type Words = (key: 'movieMost', values: { label: string; most: string }) => string

const whole = (value: unknown, otherwise: number) => typeof value === 'number' && value >= 1 ? value : otherwise

/**
 * The export dialog's duration and frame rate, held to what a movie of this page may have: at most
 * `pictures` pictures (the engine's `moviePictures`), fewer the larger the page, so the dialog
 * never offers a length the export then refuses. Each field takes what the other leaves room for,
 * and its label says so once that is less than the command itself allows.
 *
 * The dialog draws and sends the numbers in `value`, and asks for its fields before it does either.
 * One that is over the limit now, kept from the export of another page or typed before this page
 * grew, becomes the most here in `value` itself: the shared dialog would go on showing it, and send
 * the field's default in its place.
 */
export function movieFields(pictures: number, t: Words): NonNullable<ExportOptions['fields']> {
  return (value, _scope, made) => {
    const number = (name: string) => {
      const field = made.find((item) => item.name === name)
      return field?.kind === 'number' ? { most: field.max ?? Infinity, shown: whole(value[name], whole(field.default, 1)) } : { most: Infinity, shown: 1 }
    }
    const [duration, fps] = [number('duration'), number('fps')]
    const longest = Math.min(duration.most, Math.floor(pictures * 1000 / Math.min(fps.shown, fps.most)))
    const length = Math.min(duration.shown, longest)
    const fastest = Math.min(fps.most, Math.floor(pictures * 1000 / length))
    if (Number(value.duration) > length) value.duration = length
    if (Number(value.fps) > fastest) value.fps = fastest
    const held = (field: ExportField, most: number, limit: number, unit: string): ExportField => field.kind !== 'number' || most >= limit
      ? field
      : { ...field, max: most, default: Math.min(whole(field.default, most), most), label: t('movieMost', { label: field.label, most: `${most}${unit}` }) }
    return made.map((field) => field.name === 'duration' ? { ...held(field, longest, duration.most, ' ms'), default: length }
      : field.name === 'fps' ? held(field, fastest, fps.most, '') : field)
  }
}
