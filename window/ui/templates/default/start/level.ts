/** «Звать меня»: три положения и то, как их пишут поручения. */
export type Level = 'trouble' | 'important' | 'always'

export const levelOf = (said: { accept: boolean; always: boolean }): Level => (said.always ? 'always' : said.accept ? 'trouble' : 'important')
