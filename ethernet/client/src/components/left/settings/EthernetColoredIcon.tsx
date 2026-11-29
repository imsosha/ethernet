import type { FC } from '../../../lib/teact/teact';
import { memo } from '../../../lib/teact/teact';

import buildClassName from '../../../util/buildClassName';

import styles from './EthernetColoredIcon.module.scss';

type OwnProps = {
  svg: string;
  color: string;
  className?: string;
};

const EthernetColoredIcon: FC<OwnProps> = ({ svg, color, className }) => {
  return (
    <span
      className={buildClassName('ListItem-main-icon', styles.root, className)}
      style={`--color-icon-backdrop: ${color}`}
    >
      <span className={styles.glyph} dangerouslySetInnerHTML={{ __html: svg }} />
    </span>
  );
};

export default memo(EthernetColoredIcon);
