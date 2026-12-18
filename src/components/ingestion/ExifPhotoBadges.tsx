import { Camera, Clock, Image as ImageIcon, Link2, MapPin } from "lucide-react";
import type { FieldPhotoResult } from "../../types";

interface ExifPhotoBadgesProps {
  result: FieldPhotoResult;
}

function formatCoordinate(value: number | null): string {
  return value === null ? "—" : value.toFixed(6);
}

export function ExifPhotoBadges({ result }: ExifPhotoBadgesProps) {
  const { exif } = result;
  const hasGeo = exif.lat !== null && exif.lon !== null;

  return (
    <div className="rounded-xl border border-emerald-200 bg-emerald-50/60 p-4">
      <div className="flex flex-col gap-4 sm:flex-row">
        <div className="flex h-28 w-28 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-emerald-200 bg-white">
          {result.thumbnailDataUrl ? (
            <img
              src={result.thumbnailDataUrl}
              alt={`Field photo ${result.fileName}`}
              className="h-full w-full object-cover"
            />
          ) : (
            <ImageIcon className="h-8 w-8 text-emerald-400" />
          )}
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="inline-flex items-center gap-1.5 rounded-full border border-emerald-200 bg-white px-2.5 py-1 text-xs font-medium text-emerald-800">
              <MapPin className="h-3.5 w-3.5" />
              {hasGeo
                ? `${formatCoordinate(exif.lat)}, ${formatCoordinate(exif.lon)}`
                : "GPS not found"}
            </span>
            <span className="inline-flex items-center gap-1.5 rounded-full border border-emerald-200 bg-white px-2.5 py-1 text-xs font-medium text-emerald-800">
              <Clock className="h-3.5 w-3.5" />
              {exif.takenAt ?? "Timestamp not found"}
            </span>
            <span className="inline-flex items-center gap-1.5 rounded-full border border-emerald-200 bg-white px-2.5 py-1 text-xs font-medium text-emerald-800">
              <Camera className="h-3.5 w-3.5" />
              {exif.camera ?? "Camera not found"}
            </span>
          </div>
          <p className="mt-2 break-all font-mono text-[11px] text-emerald-700">
            {result.thumbnailPath}
          </p>
          {result.linkedEntities.length > 0 ? (
            <div className="mt-3 flex flex-wrap gap-2">
              {result.linkedEntities.map((link) => (
                <span
                  key={link.entityId}
                  className="inline-flex items-center gap-1.5 rounded-full border border-indigo-200 bg-indigo-50 px-2.5 py-1 text-xs font-medium text-indigo-700"
                >
                  <Link2 className="h-3.5 w-3.5" />
                  {link.entityName} · {Math.round(link.distanceMeters)} m
                </span>
              ))}
            </div>
          ) : (
            <p className="mt-3 text-xs text-emerald-700">
              No entities within 500 m were auto-linked.
            </p>
          )}
        </div>
      </div>
    </div>
  );
}
