"""Draw bench/plots/*.svg, the charts in the README, from the output of izc_benchmark in bench/silesia.csv."""
import csv, matplotlib
from pathlib import Path
matplotlib.use('svg')
import matplotlib.pyplot as plt

here = Path(__file__).parent; (here / 'plots').mkdir(exist_ok=True)
data = {}  # codec -> level -> ratio, compression MB/s, decompression GB/s
for row in csv.reader(line for line in open(here / 'silesia.csv') if line[0] != '#'):
    if ':' in row[0]: codec, level = row[0].split(':'); codec += '+' * (codec == 'misa77' and int(level) > 6); data.setdefault(codec, {})[int(level)] = float(row[1]), float(row[2]), float(row[3]) / 1000

names = {'izch': 'IZC + entropy', 'izcl': 'IZC + light entropy', 'izc': 'IZC', 'zstd': 'Zstandard', 'lz4': 'LZ4', 'zxc': 'ZXC', 'misa77': 'misa77', 'misa77+': 'misa77\n+ entropy', 'brotli': 'Brotli', 'zlib': 'zlib'}
themes = {'light': dict(surface='#ffffff', ink='#191919', soft='#666666', grid='#e7e7e7', axis='#c2c2c2', rest='#9a9a9a', izc='#38a5f8', izcl='#1c68d2', izch='#0a2c70', zstd='#f47230', lz4='#00b894', zxc='#c2378f', misa77='#8a6d00'),
          'dark': dict(surface='#0d1117', ink='#efefef', soft='#9c9c9c', grid='#24292f', axis='#474747', rest='#7d8590', izc='#a6d8ff', izcl='#4a9df5', izch='#2a62d0', zstd='#e76624', lz4='#00a888', zxc='#c2378f', misa77='#e0b100')}
for c in themes.values(): c['misa77+'] = c['misa77']
plt.rcParams.update({'font.family': ['Open Sans', 'DejaVu Sans'], 'font.size': 12, 'svg.hashsalt': 'izc'})

def style(ax, c):
    ax.set_facecolor(c['surface']); ax.grid(color=c['grid'], lw=1); ax.set_axisbelow(True); ax.tick_params(colors=c['soft'], length=0, pad=6)
    for side, spine in ax.spines.items(): spine.set_visible(side == 'bottom'); spine.set_color(c['axis'])

def save(fig, c, name, theme, title, subtitle):
    fig.text(.012, .95, title, color=c['ink'], fontsize=15, fontweight='bold'); fig.text(.012, .9, subtitle, color=c['soft'], fontsize=10.5)
    fig.savefig(here / 'plots' / f'{name}-{theme}.svg', facecolor=c['surface'], metadata={'Date': None}); plt.close(fig)

# Ratio against the speed in one column. Lines join levels in order.
def ratio(theme, c, name, column, title, axis, ticks, limits, labels, scale='linear'):
    fig, ax = plt.subplots(figsize=(9, 5.6), facecolor=c['surface']); style(ax, c); ax.set_xscale(scale); ax.minorticks_off()
    for codec in reversed(names):
        points = [(numbers[column], numbers[0]) for _, numbers in sorted(data[codec].items())]; main = codec in c
        ax.plot(*zip(*points), color=c.get(codec, c['rest']), lw=2 if main else 1.5, zorder=3 if main else 2, solid_capstyle='round')
        ax.scatter(*zip(*points), s=52 if main else 34, color=c.get(codec, c['rest']), edgecolors=c['surface'], linewidths=1.2, zorder=4 if main else 2)
    for codec, x, y in labels: ax.text(x, y, names[codec], color=c['ink'] if codec in c else c['soft'], fontsize=13 if codec in c else 11.5, fontweight='bold' if 'izc' in codec else 'normal', va='center', zorder=5)
    ax.set_xticks(ticks, [f'{t:,}' for t in ticks]); ax.set_xlim(limits); ax.set_ylim(1.35, 4.3); ax.set_yticks([1.5, 2, 2.5, 3, 3.5, 4])
    ax.set_xlabel(axis, color=c['soft'], labelpad=8); ax.set_ylabel('Compression ratio', color=c['soft'], labelpad=8)
    fig.subplots_adjust(left=.075, right=.985, top=.865, bottom=.115)
    save(fig, c, name, theme, title, 'Silesia, one core of a Ryzen 9 9950X. Up and to the right is better. A dot is a level.')

for theme, c in themes.items():
    ratio(theme, c, 'compress', 1, 'Ratio against compression speed', 'Compression, MB/s (log scale)', [5, 10, 20, 50, 100, 200, 500, 1000, 2000], (3.2, 3000),
          [('izch', 12.5, 4.12), ('izcl', 23.5, 3.38), ('izc', 7.2, 3.23), ('zstd', 3.75, 4.17), ('lz4', 520, 2.42), ('zxc', 720, 1.63), ('misa77', 112, 2.27), ('misa77+', 3.42, 3.82), ('brotli', 270, 2.9), ('zlib', 21, 3.23)], 'log')
    ratio(theme, c, 'decode', 2, 'Ratio against decompression speed', 'Decompression, GB/s', range(0, 21, 2), (0, 20.5),
          [('izch', 7.5, 4.17), ('izcl', 9.2, 3.92), ('izc', 13.8, 3.18), ('zstd', 2.45, 1.57), ('lz4', 10.45, 1.45), ('zxc', 12.1, 2.26), ('misa77', 18.5, 2.35), ('misa77+', 4.5, 3.85), ('brotli', .5, 3.86), ('zlib', .45, 2.6)])
