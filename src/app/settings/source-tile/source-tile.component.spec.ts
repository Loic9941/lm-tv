import { ComponentFixture, TestBed } from '@angular/core/testing';
import { FormsModule } from '@angular/forms';
import { NgbModalModule, NgbTooltipModule } from '@ng-bootstrap/ng-bootstrap';
import { ToastrModule } from 'ngx-toastr';

import { SourceTileComponent } from './source-tile.component';
import { TimeAgoPipe } from '../../pipes/time-ago.pipe';
import { TimeUntilPipe } from '../../pipes/time-until.pipe';
import '../../testing/tauri-stub';

describe('SourceTileComponent', () => {
  let component: SourceTileComponent;
  let fixture: ComponentFixture<SourceTileComponent>;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [
        FormsModule,
        NgbTooltipModule,
        NgbModalModule,
        // MemoryService dépend de ToastrService et NgbModal.
        ToastrModule.forRoot(),
      ],
      declarations: [SourceTileComponent, TimeAgoPipe, TimeUntilPipe],
    })
      .compileComponents();

    fixture = TestBed.createComponent(SourceTileComponent);
    component = fixture.componentInstance;
    fixture.detectChanges();
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });
});
